//! Записывает эталоны: `cargo run -p ro-fixtures -- fixtures/synthetic`.

use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;

fn main() -> ExitCode {
    let Some(folder) = std::env::args_os().nth(1).map(PathBuf::from) else {
        eprintln!("ro-fixtures <папка>");
        return ExitCode::from(2);
    };
    for sample in ro_fixtures::samples() {
        let path = folder.join(&sample.path);
        let parent = path.parent().map_or(Ok(()), fs::create_dir_all);
        if let Err(error) = parent.and_then(|()| fs::write(&path, sample.bytes)) {
            eprintln!("{}: {error}", path.display());
            return ExitCode::FAILURE;
        }
        println!("{}", sample.path);
    }
    ExitCode::SUCCESS
}
