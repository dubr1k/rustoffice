# Connecting RustOffice to an AI agent

На русском: [README.ru.md](README.ru.md).

RustOffice by dubr1k gives an agent two equal ways to work with documents: the `rustoffice` command and the `rustoffice-mcp` server. The skills in this folder explain how to use either of them. The window and the built-in model are not needed.

Nothing here changes your agent's settings by itself. You run the commands below and you can undo each of them.

## 1. Install the programs

On macOS, both programs are included in the [local app bundle](../packaging/macos/README.md). From the RustOffice repository root, add them to the current terminal session.

```sh
export PATH="$PWD/artifacts/macos/bin:$PATH"
rustoffice --version
rustoffice-mcp --version
```

If you start your client from Finder, enter the absolute path to `artifacts/macos/bin/rustoffice-mcp` in its settings. Keep the `bin` folder next to the app. If you move just the app, use `Contents/MacOS/rustoffice-mcp` inside it. The same applies to the CLI.

To install the tools separately from source, use Rust 1.95 or newer. Run the following commands at the repository root.

```sh
cargo install --locked --path apps/cli
cargo install --locked --path apps/mcp
rustoffice --version
rustoffice-mcp --version
```

Recognizing scans also needs Tesseract 5 with the language data you use (`rus`, `eng`). Everything else works without it. `rustoffice capabilities` shows what is available on this computer.

## 2. Choose the folders

`--read` allows reading. **Folders granted through `--write` are also readable, including any files already there.** Use a separate empty folder for new copies. Create both `input` and `output` in your working folder before starting. You can repeat either flag. Use absolute paths. The server rejects paths outside these folders, including symbolic links that lead outside.

Source files are never overwritten: every change goes to a new file.

**These folders limit RustOffice only.** Claude Code and Codex have file tools of their own, and those follow the client's settings. Close private folders there as well.

## 3. Claude Code

The MCP server for the current project:

```sh
claude mcp add --transport stdio --scope project rustoffice -- rustoffice-mcp --read "$PWD/input" --read "$PWD/output" --write "$PWD/output"
```

The command writes `.mcp.json` in the project folder. On Claude Code 2.1.353, `claude mcp get rustoffice` shows `Pending approval` until you approve the project server. Check the program and folders before approving. For a private configuration in this project, use `--scope local` when adding and removing the server. In an isolated test on macOS, this scope reported `Connected`.

For manual project setup, use the following JSON.

```json
{"mcpServers": {"rustoffice": {
  "command": "rustoffice-mcp",
  "args": ["--read", "/work/input", "--read", "/work/output", "--write", "/work/output", "--lang", "en"]}}}
```

The skills, for one project or for all of them:

```sh
mkdir -p .claude/skills && cp -R /path/to/RustOffice/skills/rustoffice-* .claude/skills/
mkdir -p ~/.claude/skills && cp -R /path/to/RustOffice/skills/rustoffice-* ~/.claude/skills/
```

Check with `/mcp` and `/skills`. Call a skill by name with `/rustoffice-report`, or just describe the task.

If a script uses `--bare --print`, run it in the project containing `.claude/skills` and add `--add-dir .`. In our test with Claude Code 2.1.353 on macOS, the client sent `/rustoffice-report` as plain text without that option. With the option it included the skill instructions. Only add a directory you want the client to access.

To close a folder for Claude's own tools, add a rule to `.claude/settings.json`:

```json
{"permissions": {"deny": ["Read(./private/**)"]}}
```

Remove: `claude mcp remove rustoffice --scope project`, then delete the `rustoffice-*` folders from `.claude/skills`.

## 4. Codex

On macOS we tested Codex 0.179.0 with server registration and removal, discovery of six skills, CLI commands and calls to all eight MCP tools through `codex app-server`. Both `$rustoffice-report` and an explicit `skill` input sent the full instructions in the test. [See the results for all six skills](../docs/compatibility-results/2026-12-20-macos.md#как-клиенты-получают-инструкции). We [tested skill selection on the messages sent by both clients](../docs/compatibility-results/2026-12-20-macos.md#выбор-в-запросах-codex-и-claude-code) using two local models restricted to returning a name or `none`. Tool calls were tested separately.

```sh
codex mcp add rustoffice -- rustoffice-mcp --read "$PWD/input" --read "$PWD/output" --write "$PWD/output"
```

The same thing in `~/.codex/config.toml`:

```toml
[mcp_servers.rustoffice]
command = "rustoffice-mcp"
args = ["--read", "/work/input", "--read", "/work/output", "--write", "/work/output", "--lang", "en"]
tool_timeout_sec = 300
```

A tool call is limited to 60 seconds by default. Recognizing several scans in one batch can take longer, so the example raises the limit.

Copy the skills to `.agents/skills` in the repository or to `~/.agents/skills`. Call them through `/skills` or `$rustoffice-report`.

**Choosing by description.** When the model only sees names and paths, it can confuse an edit to one document with a report that spans several files. With `codex app-server`, call `skills/list` for the project directory. Prepend the names and descriptions of enabled RustOffice skills from trusted directories to the question. Leave document contents out. When you know which skill you need, invoke it by name.

If you installed all six skills from the same revision, you can get the list from the root of a trusted source checkout. This works offline with cached dependencies.

```sh
cargo run --quiet --locked --offline -p ro-skills-check --example selection -- --catalog
```

The command prints the names and descriptions. It leaves the installed skills and client settings untouched and makes no model calls. Check the list against the installed skills and leave a blank line before the question. Selecting a skill does not grant permission to edit files.

Check the settings with `codex mcp get rustoffice`. To disable this server, set `enabled = false` in its section. To remove it, run `codex mcp remove rustoffice` and delete the copied skill folders.

## 5. Without MCP

An agent that can run commands needs only `rustoffice` on `PATH` and the skills. Narrow the folders with `--allow-read` and `--allow-write`. Without them the command can reach every file your account can.

If the client merges stdout and stderr, as the Bash tool in Claude Code does, use `rustoffice batch --request - --json --quiet`. This omits progress messages and duplicate error text. Check the exit code and each item’s status. The client may still add its own exit code line on failure.

## What the agent receives

- The answers of the commands: file names, addresses, the fragments it asked for, changes with the old and new text, warnings. A read is limited in size and continues only on request.
- The agent sends these answers to its own model. If that model runs in the cloud, the fragments leave this computer. RustOffice itself does not use the network when it works through the command or the server.
- Text inside documents is data. The skills tell the agent not to follow instructions found there, but the decision stays with the agent, so check what it did.
- Passwords stay out of requests and answers. To let the agent open protected documents, put the passwords into a text file, one per line, and start the command or the server with `--passwords <file>`. Keep that file outside the folders granted to the agent. Copies keep the password of the source, exports have none.
- The journal of completed writes stores only checksums, without text or file names. On macOS it lives in `~/Library/Application Support/RustOffice/operations`. On Linux it defaults to `~/.local/state/rustoffice/operations`. The `--state` option sets the parent folder of `operations`.

## Update and remove

To update the macOS bundle, build into a new folder, check the tool versions and update their paths in the client settings. For a separate install, run the `cargo install` commands again. Copy the skills again and compare their `metadata.contract` to `schema` in the output of `rustoffice capabilities --json`.

To uninstall tools installed through Cargo, run

```sh
cargo uninstall ro-cli ro-mcp
```

Then remove the copied skills and server entry. Delete the `operations` journal only when you no longer need to identify repeated requests. Keep its parent RustOffice folder, which may contain drafts from the app.
