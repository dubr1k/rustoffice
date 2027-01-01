[Русский](README.md) · **English**

# RustOffice Relay on your own VPS

RustOffice 0.1.4 only needs a server for co-editing. One server with a TCP port accessible to every participant is enough. A VPS, LAN or VPN will work. Hosts and guests connect outbound. Their computers need no public IP addresses or port forwarding.

The host keeps the document tab open, admits guests and saves the document. The editors encrypt the content end to end. Relay sees network addresses, room identifiers and traffic volume. It does not store documents or edit history.

## First installation

On Linux, use systemd with `LoadCredential` support, Rust 1.95 or later with Cargo, a linker and access to crates.io or a populated Cargo cache. The source archive includes just the two server crates, a dependency lockfile, the installer and documentation. Build as an unprivileged user. If you are already in the source directory, start at `cargo build`.

```sh
tar -xzf rustoffice-relay-0.1.4-source.tar.gz
cd rustoffice-relay-0.1.4
cargo build --locked --release -p rustoffice-relay
sudo sh packaging/relay/install.sh --lang en
```

The installer opens a setup wizard. When running a remote SSH command, allocate a terminal with `ssh -t`.

1. **Public address.** Enter the hostname or IP your participants will use to reach the VPS. Replace `relay.example.org` with your own address. The wizard adds `:7443` if you omit the port. Use brackets around an IPv6 address, for example `[2001:db8::1]:7443`.
2. **Listen address.** Leave this blank to listen on all IPv4 interfaces on the public port. A public IPv6 address defaults to `[::]`. You can specify a single interface such as `10.0.0.5:7443`. The service needs a local port between 1024 and 65535.
3. **Review settings.** Check both addresses. Press **Y** to save and continue installation. **Esc** goes back one step or cancels installation on the first screen. **Ctrl+U** clears a field.

The installer copies the program from `target/release` to `/usr/local/bin`, creates a private file at `/etc/rustoffice-relay/relay.conf` and enables autostart. systemd runs the service under a dedicated temporary user and passes it a read-only copy of the configuration. The service command line contains no secret. Repeating the installation will not overwrite the configuration.

Allow incoming connections to the selected TCP port at your provider and on the VPS. Limit access to participant networks where possible. If you use port forwarding, check the mapping between public and local addresses. The installer leaves firewall rules unchanged. Relay uses a custom TCP protocol. HTTP proxies and HTTPS termination on this port are unsuitable.

## Terminal dashboard

```sh
sudo /usr/local/bin/rustoffice-relay tui --lang en
```

You can also run `sudo rustoffice-relay` if the program is on PATH. With no command, Relay opens the menu in a terminal and prints help in a pipe. The minimum terminal size is 48×16. **F2** switches between English and Russian even while editing a field. **L** does the same on the main menu. Without `--lang ru` or `--lang en`, the first nonempty value of `LC_ALL`, `LC_MESSAGES` and `LANG` selects English for `en*` and Russian otherwise. Menu changes last until you exit.

Use the arrow keys and **Enter**, or press a number. **R** reloads the file and service state. **Q** exits the menu.

| Action | What happens |
| --- | --- |
| 1. Edit addresses | Keeps the key. Send hosts an updated profile after changing the public address. Restart the service after changing the listen address. |
| 2. Test connection | Creates a temporary room to test both directions through a running server. Check external access separately. |
| 3. Host profile | Shows the secret for 30 seconds after confirmation. Press any key to hide it sooner. |
| 4. Rotate key | Type `ROTATE` and press Enter. All hosts will need a new profile. |
| 5–7. Start, restart, stop | Available for the installed systemd service with its default configuration path. Restarting or stopping closes active connections. |

Saving settings leaves the service running as before. Ask hosts to save their documents before any interruption. If another administrator changes the file during editing, return to the menu, press **R** and review the new settings.

## Start a session

**Administrator** — Test the connection in the menu and send the private profile to the host over a secure channel. If copying from the terminal introduces line breaks, run `sudo rustoffice-relay profile` in a private terminal to print the secret as one line. The `rustoffice-relay://…` string grants permission to create rooms. All hosts on one server share the same key. Keep it out of public posts, logs and guest invitations.

**Host** — Open a document and choose File → Collaboration → Co-editing…. Paste the entire profile, check the address and select Start. You can remember the profile until the window closes. Copy a read or edit invitation and send it directly to the intended guest. Verify who requested access before admitting them.

**Guest** — Choose File → Collaboration → Join with an invitation…. Paste the `rustoffice-join://…` invitation, check the address, enter a name and select Ask to join. Use the same version of RustOffice with Relay support. Invitations from the previous direct connection mode are incompatible.

## Commands for scripts and troubleshooting

To install without the wizard after building, run `sudo sh packaging/relay/install.sh --lang en relay.example.org:7443`. You may provide the local IP and port as a second address. The installer accepts the language before other arguments. The program accepts it before or after a command.

```sh
rustoffice-relay --help --lang en
sudo rustoffice-relay check
sudo rustoffice-relay status
sudo rustoffice-relay probe
sudo systemctl status rustoffice-relay.service
sudo journalctl -u rustoffice-relay.service -n 30 --no-pager
```

`check` validates the file without network access. `status` also queries the service state. The `public`, `listen` and `systemd` fields are identical in both languages. `probe` tests local traffic with a five-second timeout. If it succeeds and external clients still cannot connect, check DNS, TCP rules and the current host profile. For an end-to-end test, open a test document and invite a guest on another network.

`set --public relay.example.org:7443` changes the address in invitations. `set --listen 10.0.0.5:7443` changes the local address. You may set both at once. Omitted fields keep their values. Service commands are `start`, `restart --yes` and `stop --yes`.

## Upgrade or revoke access

To upgrade, build the new source package and run the following commands. The installer preserves the profile and restarts the service if it was running.

```sh
cargo build --locked --release -p rustoffice-relay
sudo sh packaging/relay/install.sh --lang en --update
sudo rustoffice-relay status
sudo rustoffice-relay probe
```

If a profile leaks or a host loses access, end active sessions. Rotate the key in the menu or run `sudo rustoffice-relay rotate-key --yes`. The old key remains active until restart. Run `sudo rustoffice-relay restart --yes`, test the connection and send the new profile to the remaining hosts. If only a guest invitation leaks, the host can end that session and create a new one.

## Run manually without systemd

For a single-machine test, run the following after building. You may replace `init` with `setup --config PATH` to create the file interactively. Use `tui --config PATH` for later changes. A custom configuration path disables system service controls.

```sh
relay=./target/release/rustoffice-relay
dir=$(mktemp -d)
"$relay" init --public 127.0.0.1:7443 --listen 127.0.0.1:7443 --config "$dir/relay.conf"
"$relay" check --config "$dir/relay.conf"
"$relay" serve --config "$dir/relay.conf"
```

Press Ctrl+C to stop the server. The file contains a secret and remains on disk after shutdown. For continued use, choose a private directory and file mode 0600 or 0400. Use the same file when restarting `serve`.
