//! Before a rebuild is called ready, its source is read the way a person would before shipping
//! it: no credential may be in it (an API key, a token, a private key), and what is still
//! unfinished is counted. A credential fails the check, with the file and line and the value
//! masked; unfinished code (stubs, `TODO`, placeholder text) is reported but doesn't fail, as a
//! faithful copy can keep the original's own unfinished corners.

use super::*;
use craft_anything_analysis::standin::looks_secret;

/// Folders that hold what a build made or fetched, not the project's own source.
pub(crate) const SKIP_DIRS: &[&str] = &["build", "target", "node_modules", ".git", "DerivedData", ".build", "dist", "Pods", ".venv", "__pycache__", "shots"];
/// Files larger than this are data, not source.
const MAX_FILE: u64 = 1024 * 1024;
/// At most this many findings are named in the note.
const LISTED: usize = 8;

/// Markers of code that isn't finished yet (lower case).
const UNFINISHED: &[&str] =
    &["todo", "fixme", "lorem ipsum", "not implemented", "unimplemented", "fatalerror(\"", "recovered body did not compile", "implementation goes here"];

/// One credential found: where, and its first characters.
#[derive(Debug, Clone, PartialEq)]
pub struct Secret {
    pub file: String,
    pub line: usize,
    pub shown: String,
}

/// What the scan found in the project's source.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Scan {
    pub files: usize,
    pub secrets: Vec<Secret>,
    /// Lines with an unfinished-code marker, as `file:line`.
    pub unfinished: Vec<String>,
}

fn is_source(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else { return false };
    meta.is_file() && meta.len() <= MAX_FILE
}

/// A value shown without giving it away: its first four characters.
fn masked(token: &str) -> String {
    format!("{}…", token.chars().take(4).collect::<String>())
}

/// The credential-shaped words of a line: tokens split at what can't be part of one.
fn secrets_in(line: &str) -> impl Iterator<Item = &str> {
    line.split(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))).filter(|t| t.len() >= 8 && looks_secret(t))
}

/// Read the text files under `app` (not what builds made) for credentials and unfinished code.
pub fn scan(app: &Path) -> Scan {
    let mut out = Scan::default();
    let mut stack = vec![app.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        let mut entries: Vec<_> = entries.flatten().map(|e| e.path()).collect();
        entries.sort();
        for p in entries {
            let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            if p.is_dir() {
                if !SKIP_DIRS.contains(&name.as_str()) && !name.ends_with(".xcodeproj") && !name.ends_with(".xcassets") {
                    stack.push(p);
                }
                continue;
            }
            if !is_source(&p) {
                continue;
            }
            // A file that isn't UTF-8 text is a picture, a sound or a binary.
            let Ok(text) = std::fs::read_to_string(&p) else { continue };
            out.files += 1;
            let rel = p.strip_prefix(app).unwrap_or(&p).display().to_string();
            for (i, line) in text.lines().enumerate() {
                if line.contains("-----BEGIN") && line.contains("PRIVATE KEY") {
                    out.secrets.push(Secret { file: rel.clone(), line: i + 1, shown: "a private key".into() });
                }
                for t in secrets_in(line) {
                    out.secrets.push(Secret { file: rel.clone(), line: i + 1, shown: masked(t) });
                }
                let lower = line.to_lowercase();
                if UNFINISHED.iter().any(|m| lower.contains(m)) {
                    out.unfinished.push(format!("{rel}:{}", i + 1));
                }
            }
        }
    }
    out
}

pub struct ReleaseCheck;

impl Check for ReleaseCheck {
    fn id(&self) -> &'static str {
        "release"
    }

    /// A person's own project keeps its own rules; a rebuild is read before it's called ready.
    fn applies(&self, cx: &CheckCx) -> bool {
        !cx.ws.manifest.own_project()
    }

    fn can_refine(&self, result: &CheckResult) -> bool {
        !result.passed
    }

    fn run(&self, cx: &mut CheckCx) -> Result<CheckResult, ToolError> {
        let s = scan(&cx.ws.app_dir());
        let passed = s.secrets.is_empty();
        let mut note = if passed {
            format!("Read {} source file(s) before release: no API key, token or private key in them.", s.files)
        } else {
            let found: Vec<String> = s.secrets.iter().take(LISTED).map(|x| format!("app/{}:{} ({})", x.file, x.line, x.shown)).collect();
            format!(
                "Read {} source file(s) before release: {} credential(s) are in the source: {}. Remove each one: read it at run time from the person's settings or the Keychain, or leave the feature off until they give one.",
                s.files,
                s.secrets.len(),
                found.join(", ")
            )
        };
        if !s.unfinished.is_empty() {
            let listed: Vec<&str> = s.unfinished.iter().take(LISTED).map(String::as_str).collect();
            note.push_str(&format!(
                " {} line(s) are marked unfinished (stubs, TODO, placeholder text), e.g. {}. Finish what the original does; leave what the original itself leaves unfinished.",
                s.unfinished.len(),
                listed.join(", ")
            ));
        }
        let claims =
            vec![craft_anything_engine::workspace::Claim::new("No credential is in the source", passed, "an API key, token or private key is written in it")];
        Ok(CheckResult { claims, ..CheckResult::new(self.id(), cx.round, passed, note) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_in_the_source_is_found_masked_and_build_output_is_not_read() {
        let d = tempfile::tempdir().unwrap();
        let app = d.path();
        std::fs::create_dir_all(app.join("Sources")).unwrap();
        std::fs::create_dir_all(app.join("build/Debug")).unwrap();
        let key = "sk-ant-api03-abcdefghijklmnopqrstuvwxyz0123";
        std::fs::write(app.join("Sources/Client.swift"), format!("let a = 1\nlet key = \"{key}\" // TODO move\n")).unwrap();
        std::fs::write(app.join("build/Debug/copy.swift"), format!("let key = \"{key}\"\n")).unwrap();
        std::fs::write(app.join("Sources/View.swift"), "Text(\"Session tokens expire\")\n").unwrap();

        let s = scan(app);
        assert_eq!(s.secrets.len(), 1, "{s:?}");
        let found = &s.secrets[0];
        assert!(found.file.ends_with("Client.swift") && found.line == 2);
        assert!(!found.shown.contains("abcdefgh"), "the value isn't shown: {}", found.shown);
        assert_eq!(s.unfinished, vec![format!("Sources{}Client.swift:2", std::path::MAIN_SEPARATOR)]);

        std::fs::write(app.join("Sources/Client.swift"), "let key = Settings.apiKey\n").unwrap();
        assert!(scan(app).secrets.is_empty(), "words about tokens aren't tokens");
    }
}

/// Reads a real project when `RELEASE_SCAN_DIR` names its app folder.
#[cfg(test)]
mod live {
    #[test]
    fn a_real_project_is_read() {
        let Some(dir) = std::env::var_os("RELEASE_SCAN_DIR") else { return };
        let s = super::scan(std::path::Path::new(&dir));
        println!("files {} secrets {:?} unfinished {} e.g. {:?}", s.files, s.secrets, s.unfinished.len(), s.unfinished.iter().take(5).collect::<Vec<_>>());
        assert!(s.files > 0);
    }
}
