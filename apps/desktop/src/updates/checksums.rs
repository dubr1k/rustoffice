//! Запросы к серверу подменяем только в тесте. Проверяется тот же путь, что в окне.
use super::*;
use sha2::{Digest, Sha256};

pub(super) fn fixture(pkg: &Package, sums: &[u8]) -> serde_json::Value {
    json!({
        "tag_name":format!("v{}",pkg.version), "draft":false,"prerelease":false,
        "assets":[
            {"name":pkg.name,"digest":format!("sha256:{}",pkg.hash),"size":pkg.size,"state":"uploaded"},
            {"name":"SHA256SUMS","digest":format!("sha256:{}",release::hex_digest(&Sha256::digest(sums))),
             "size":sums.len(),"state":"uploaded"}
        ]
    })
}

pub(super) fn resolve(
    metadata: &serde_json::Value,
    current: &str,
    sums: &[u8],
) -> Result<Option<Package>, Failure> {
    let mut requests = Vec::new();
    let result = release::latest(metadata.to_string().as_bytes(), current, |url, limit| {
        requests.push(url.to_string());
        assert!(url.ends_with("/SHA256SUMS"), "лишний запрос {url}");
        assert!(limit <= 65536);
        Ok(sums.to_vec())
    });
    if matches!(result, Ok(Some(_))) {
        assert_eq!(requests.len(), 1);
    }
    result
}

pub(super) fn from_previous(pkg: &Package, current: &str) -> Package {
    let sums = format!("{}  {}\n", pkg.hash, pkg.name);
    let response = fixture(pkg, sums.as_bytes());
    resolve(&response, current, sums.as_bytes())
        .unwrap()
        .unwrap()
}

#[test]
fn github_checksums_from_013_and_across_major_versions() {
    for (from, to) in [
        ("0.1.2", "0.1.3"),
        ("0.1.3", "0.1.4"),
        ("0.1.3", "1.2.0"),
        ("0.1.4", "0.1.10"),
        ("1.2.0", "2.0.0"),
    ] {
        let pkg = Package {
            version: to.to_owned(),
            name: release::archive(to, OS, ARCH).unwrap(),
            ..package()
        };
        let found = from_previous(&pkg, from);
        assert_eq!(found.name, pkg.name);
        assert_eq!(found.hash, pkg.hash);
        assert_eq!(found.size, pkg.size);
    }
}

#[test]
fn checksum_assets_must_be_unique_uploaded_and_consistent() {
    let pkg = package();
    let line = format!("{}  {}\n", pkg.hash, pkg.name);
    let sums = line.as_bytes();
    let data = fixture(&pkg, sums);
    let invalid = |v: &serde_json::Value, bytes: &[u8]| {
        assert!(matches!(resolve(v, "0.1.3", bytes), Err(Failure::Invalid)));
    };
    for index in 0..=1 {
        for (field, value) in [
            ("size", json!(0)),
            ("state", json!("open")),
            ("digest", json!(null)),
            ("digest", json!("sha1:123")),
            ("digest", json!(format!("sha256:{}", "0".repeat(64)))),
        ] {
            let mut bad = data.clone();
            bad["assets"][index][field] = value;
            invalid(&bad, sums);
        }
        let mut bad = data.clone();
        bad["assets"]
            .as_array_mut()
            .unwrap()
            .push(data["assets"][index].clone());
        invalid(&bad, sums);
    }
    let mut missing = data.clone();
    missing["assets"].as_array_mut().unwrap().pop();
    invalid(&missing, sums);
    let mut wrong = data.clone();
    wrong["assets"][1]["size"] = json!(sums.len() + 1);
    invalid(&wrong, sums);
    invalid(&data, line.to_uppercase().as_bytes());
    for text in [
        line.repeat(2),
        line.replace(&pkg.name, "foreign.zip"),
        line.replace(&pkg.hash, &"1".repeat(64)),
        format!("{line}invalid  {}", pkg.name),
        format!("{}  ../{}", pkg.hash, pkg.name),
    ] {
        invalid(&fixture(&pkg, text.as_bytes()), text.as_bytes());
    }
}

#[test]
fn legacy_release_requires_its_signature_and_has_no_fallback() {
    let pkg = Package {
        name: release::archive("0.1.2", OS, ARCH).unwrap(),
        version: "0.1.2".into(),
        ..package()
    };
    let sums = format!("{}  {}\n", pkg.hash, pkg.name);
    let response = fixture(&pkg, sums.as_bytes()).to_string();
    let mut requests = Vec::new();
    let result = release::latest(response.as_bytes(), "0.1.1", |url, _| {
        requests.push(url.to_string());
        if url.ends_with("/SHA256SUMS.sig") {
            return Err(Failure::Network);
        }
        Ok(sums.as_bytes().to_vec())
    });
    assert!(matches!(result, Err(Failure::Network)));
    assert_eq!(requests, [pkg.url("SHA256SUMS"), pkg.url("SHA256SUMS.sig")]);
}
