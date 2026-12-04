//! RevIn in the study: when the RevIn module is installed (a plugin with `module = true` whose
//! tools include `recover_swift`), a Deep-mode study of an iOS/macOS app or an Android package
//! hands the parts RevIn does best to it, and tells the builder which system to ask for what.
//!
//! The split comes from a measured comparison on a real release build (an iOS app with an
//! Android package inside), against its source:
//!
//! - RevIn: Swift types, fields, enum cases and conformances from reflection metadata (Craft's
//!   symbol-based list finds none of a stripped app's own types), function and file names,
//!   readable logic (Ghidra pseudocode lifted to Swift), Kotlin declarations from an APK, and
//!   running an iOS app in the Simulator.
//! - Craft: code signature and entitlements, Info.plist, Mach-O and libraries, fast navigation
//!   (cross-references, call graph, search, bytes), an APK's manifest, signature and method
//!   bytecode, assets as they are, and building and checking the rebuild.
//! - Both: strings (each finds literals the other misses; together they find the most).

use super::*;

/// Where RevIn's study output goes, under the capture folder.
pub(super) const REVIN_DIR: &str = "revin";
const SWIFT_TOOL: &str = "revin_recover_swift";
const ANDROID_TOOL: &str = "revin_recover_android";
const SIMULATOR_TOOL: &str = "revin_run_simulator";
const API_TOOL: &str = "revin_reverse_api";
const REVIEWS_TOOL: &str = "revin_app_reviews";
const COMPETITORS_TOOL: &str = "revin_app_competitors";
/// Where RevIn's comparison with the apps people pick instead goes, under [`REVIN_DIR`].
pub(super) const COMPETITORS_DIR: &str = "competitors";
/// Where RevIn's reading of the original's public reviews goes, under [`REVIN_DIR`].
pub(super) const REVIEWS_DIR: &str = "reviews";
/// How many of the site's code files that weren't loaded RevIn may fetch to read what they can call
/// (public files from the site's own asset folder; about 0.5 MB each).
const FETCH_CODE: u32 = 300;
/// Where RevIn's description of a website's API goes, under [`REVIN_DIR`] (and, for an app, under
/// [`DYNAMIC_DIR`]).
pub(super) const API_DIR: &str = "api";
/// Where the original's screens from the Simulator go, under [`REVIN_DIR`].
pub(super) const DYNAMIC_DIR: &str = "dynamic";
/// Where an iOS rebuild starts from RevIn's recovered package, under the app folder.
pub(super) const RECOVERED_DIR: &str = "Recovered";
/// Where RevIn's package with the original's functions rewritten as Swift goes, under [`REVIN_DIR`].
const LOGIC_DIR: &str = "logic";
/// The most RevIn may spend (in Claude usage, as dollars) rewriting functions in one study.
const LOGIC_BUDGET_USD: f64 = 10.0;
/// The stack whose build starts from RevIn's recovered Swift package.
const SWIFT_STACK: &str = "SwiftUI (iOS)";

/// Told to the builder when the app starts from RevIn's recovered package (`app/Recovered`).
pub(super) const RECOVERED_BRIEF: &str = "- app/Recovered/ is the original's own architecture, recovered by RevIn from its Swift metadata: \
a Swift package with every module, type, stored property, enum case and conformance of the original, and it builds for the Simulator as it is. \
Start from it; don't write these types again elsewhere. Add it to app/project.yml as a local package (`packages: Recovered: path: Recovered`) \
and make the app target depend on the modules it needs, so the app is a thin `@main` over them. \
Then make it work in place: give the types their behaviour (function bodies, computed properties, the views' `body`), \
keeping each name, field and case as RevIn recovered it. Where the original's code is needed, ask revin_recover_swift with logic true \
or read Ghidra's pseudocode; capture/revin/swift/ARCHITECTURE.md says which module holds what. \
Where app/Recovered/Sources/<module>/Logic/ exists, those are the original's own functions rewritten as Swift by RevIn \
(each marked `// RevIn-fn:` with its source): use them as they are, and give each one RevIn left as a stub \
(\"recovered body did not compile\") its body from the original's pseudocode.";

/// Which system the builder asks for what, in its brief (when RevIn's study output exists).
pub(super) const ROUTING_BRIEF: &str = "- Two engines studied the original; ask each for what it does best.\n  \
RevIn (its output is in capture/revin/, and its tools are the revin_* tools): Swift types, their fields, enum cases and protocol conformances \
(capture/revin/swift/Sources and RECOVERY_REPORT.json are exact: use these names and shapes), function and original file names, \
readable logic (revin_recover_swift with logic true rewrites function bodies as Swift from Ghidra's pseudocode), Kotlin declarations of an Android package \
(capture/revin/android/), and running an iOS app in the Simulator for its screens and UI tree (revin_run_simulator).\n  \
Craft (the native_*, apple_*, android_* tools): code signature and entitlements (apple_signature_show), Info.plist (apple_plist_show), \
Mach-O and libraries (apple_macho_show, apple_dylibs_resolve), finding your way in the code (native_xrefs_list, native_call_graph_show, native_strings_find, native_bytes_show), \
an Android package's manifest, components and method bytecode (android_package_show, android_components_list, android_method_show), and assets as they are (apple_assets_list).\n  \
When capture/revin/dynamic/ has screen_NN.png, those are the original's own screens on an iPhone: match them, \
and keep the app an iOS app (the person asked to recreate an iOS app); the screenshot check compares your build's picture with them.\n  \
Strings: use both, capture/revin/swift/RECOVERED_STRINGS.json and native_strings_browse; each finds text the other misses. \
RECOVERED_STRINGS.json → strings says which functions use each text (name, address, type): put the text in that type's code.\n  \
When capture/revin/swift/Interface/ exists, the original's storyboards and nibs were read back (INTERFACE.md to read, INTERFACE.json \
for the details): each screen's controller class, title and segues, its views with frames, texts, fonts and images, its outlets and \
the actions its controls send. Build those screens with the same controllers, outlet names, action selectors, segue identifiers and layout.\n  \
RevIn's RECOVERY_REPORT.json → functions lists every function of the original by module and type with its address: \
read one's code with native_function_pseudocode at that address before writing it.\n  \
In capture/revin/dynamic/probe, tap_NN_MM.json says what pressing each control of the original does \
(what opens, the title after, the texts that appear), with a picture: make the same press do the same. \
network.json lists the requests the original made, defaults.json its UserDefaults keys and their types, files.json the files it wrote: \
use the same keys and file names. When capture/revin/dynamic/api/ exists, it is the API the original talked to, read from that traffic \
(API_REPORT.json and openapi.json: endpoints, path and query parameters, request and response JSON schemas, the auth scheme; never values): \
call the same endpoints with the same shapes. Craft's check presses the build's controls the same way and compares.\n  \
capture/revin/swift/Extras/ holds the original's watch app and widgets, recovered and building, should they be asked for.\n  \
For the app's own pictures and sounds, revin_extract_media copies them out as they are (it adds nothing); \
don't take findings from revin_hunt_hidden, revin_explore_agents or revin_security_audit as facts about the app: \
they report template results the app doesn't contain.";

/// An iOS/macOS app (bundle, .ipa) or a Mach-O program.
pub(super) fn is_apple(path: &Path) -> bool {
    if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("app") || e.eq_ignore_ascii_case("ipa")) {
        return true;
    }
    let mut magic = [0u8; 4];
    std::fs::File::open(path).and_then(|mut f| std::io::Read::read_exact(&mut f, &mut magic)).is_ok()
        && matches!(magic, [0xcf, 0xfa, 0xed, 0xfe] | [0xca, 0xfe, 0xba, 0xbe] | [0xca, 0xfe, 0xba, 0xbf])
}

/// Android packages: the target itself, or ones shipped inside an app bundle (a few levels down).
pub(super) fn android_packages(path: &Path) -> Vec<PathBuf> {
    fn walk(dir: &Path, depth: u32, out: &mut Vec<PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        for e in entries.flatten() {
            let p = e.path();
            if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("apk")) && p.is_file() {
                out.push(p);
            } else if depth > 0 && p.is_dir() {
                walk(&p, depth - 1, out);
            }
            if out.len() >= 8 {
                return;
            }
        }
    }
    if path.extension().is_some_and(|x| x.eq_ignore_ascii_case("apk")) {
        return vec![path.to_path_buf()];
    }
    let mut out = Vec::new();
    if path.is_dir() {
        walk(path, 3, &mut out);
    }
    out.sort();
    out
}

/// The original's screens RevIn photographed in the Simulator (`screen_NN.png`), in order: the
/// screenshot check compares the build with these.
pub(super) fn original_screens(capture: &Path) -> Vec<PathBuf> {
    let dir = capture.join(REVIN_DIR).join(DYNAMIC_DIR);
    let mut out: Vec<PathBuf> = std::fs::read_dir(&dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "png") && p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("screen_")))
        .collect();
    out.sort();
    out
}

/// The RevIn study output exists for this capture.
pub(super) fn studied(capture: &Path) -> bool {
    capture.join(REVIN_DIR).is_dir()
}

/// RevIn's recovered package built (its own xcodebuild check, with self-healing, passed).
fn recovered_builds(dir: &Path) -> bool {
    std::fs::read(dir.join("RECOVERY_REPORT.json"))
        .ok()
        .and_then(|raw| serde_json::from_slice::<Value>(&raw).ok())
        .is_some_and(|v| v["build"]["ok"].as_bool() == Some(true))
}

/// The app starts from RevIn's recovered package.
pub(super) fn seeded(app: &Path) -> bool {
    app.join(RECOVERED_DIR).join("Package.swift").is_file()
}

/// Copy the recovered package (its manifest and sources, not RevIn's reports or extras) into
/// `app/Recovered`, unless the app already has one: the builder's work there is kept.
fn seed(from: &Path, app: &Path) -> std::io::Result<bool> {
    fn copy(from: &Path, to: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(to)?;
        for e in std::fs::read_dir(from)?.flatten() {
            let (src, dst) = (e.path(), to.join(e.file_name()));
            if e.file_type()?.is_dir() { copy(&src, &dst)? } else { std::fs::copy(&src, &dst).map(drop)? }
        }
        Ok(())
    }
    if seeded(app) {
        return Ok(false);
    }
    let to = app.join(RECOVERED_DIR);
    for part in ["Package.swift", "Sources", "ObjCHeaders"] {
        let src = from.join(part);
        if src.is_dir() {
            copy(&src, &to.join(part))?;
        } else if src.is_file() {
            std::fs::create_dir_all(&to)?;
            std::fs::copy(&src, to.join(part))?;
        }
    }
    Ok(true)
}

/// What RevIn's logic pass reported (`LOGIC_REPORT.json`): whether the package with the
/// rewritten functions built, how many functions it rewrote, how many didn't compile and were left
/// as stubs, and what it cost.
#[derive(Debug, Default, PartialEq)]
pub(super) struct Logic {
    pub builds: bool,
    pub members: u64,
    pub stubbed: u64,
    pub cost_usd: f64,
    /// Compiled functions compared with the original's machine code (calls, strings, size), and
    /// how many of them do something else.
    pub parity_measured: u64,
    pub parity_differs: u64,
}

pub(super) fn logic_report(dir: &Path) -> Option<Logic> {
    let v: Value = serde_json::from_slice(&std::fs::read(dir.join("LOGIC_REPORT.json")).ok()?).ok()?;
    let n = |k: &str| v[k].as_u64().unwrap_or(0);
    Some(Logic {
        builds: v["build_ok"].as_bool() == Some(true),
        members: n("members"),
        stubbed: n("stubbed"),
        cost_usd: v["cost_usd"].as_f64().unwrap_or(0.0),
        parity_measured: v["machine_parity"]["measured"].as_u64().unwrap_or(0),
        parity_differs: v["machine_parity"]["differs"].as_u64().unwrap_or(0),
    })
}

/// What RevIn's probe pressed and saw while the original ran (`DYNAMIC_REPORT.json`), as a notes
/// line (empty when it says nothing about it).
fn dynamic_line(dir: &Path) -> String {
    let Some(v) = std::fs::read(dir.join("DYNAMIC_REPORT.json")).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()) else {
        return String::new();
    };
    let n = |v: &Value| v.as_u64().unwrap_or(0);
    let mut bits = Vec::new();
    if v["taps_summary"].is_object() {
        bits.push(format!(
            "it pressed {} control(s) and skipped {} it couldn't press safely (probe/tap_NN_MM.json)",
            n(&v["taps_summary"]["pressed"]),
            n(&v["taps_summary"]["skipped"])
        ));
    }
    if v["network"].is_object() {
        bits.push(format!("the app made {} request(s) (probe/network.json)", n(&v["network"]["requests"])));
        if v["network"]["api"].is_object() {
            bits.push(format!(
                "RevIn read the API it talked to: {} endpoint(s) of its own, {} with a response schema (api/API_REPORT.json, api/openapi.json)",
                n(&v["network"]["api"]["endpoints"]),
                n(&v["network"]["api"]["with_response_schema"])
            ));
        }
    }
    if v["app_data"].is_object() {
        bits.push(format!(
            "it kept {} UserDefaults key(s) and wrote {} file(s) (probe/defaults.json, probe/files.json)",
            n(&v["app_data"]["defaults_keys"]),
            n(&v["app_data"]["files_written"])
        ));
    }
    if bits.is_empty() { String::new() } else { format!("- While it ran, {}.\n", bits.join("; ")) }
}

/// The AI services an `API_REPORT.json` in one of `dirs` saw the program call: "provider kind" (deduplicated).
fn ai_services(dirs: &[PathBuf]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for d in dirs {
        let Some(v) = std::fs::read(d.join("API_REPORT.json")).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()) else { continue };
        for a in v["ai"].as_array().into_iter().flatten() {
            let kind = a["kind"].as_str().unwrap_or("other");
            if matches!(kind, "health" | "model_list") {
                continue;
            }
            let line = format!(
                "{} {}{}",
                a["provider"].as_str().unwrap_or("?"),
                kind.replace('_', " "),
                if a["streaming"].as_bool().unwrap_or(false) { " (streaming)" } else { "" }
            );
            if !out.contains(&line) {
                out.push(line);
            }
        }
    }
    out
}

/// The notes' line on AI in the original: the AI services it called (RevIn's API_REPORT.json in
/// `api_dirs`), the model names and instructions to models in its code (`swift`'s
/// RECOVERED_STRINGS.json) and the models it carries (RECOVERY_REPORT.json → resources.ml_models).
fn ai_line(swift: &Path, api_dirs: &[PathBuf]) -> String {
    let json = |p: PathBuf| std::fs::read(p).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok());
    let mut bits = Vec::new();
    let services = ai_services(api_dirs);
    if !services.is_empty() {
        bits.push(format!("it called {} (api/API.md → AI services)", services.join(", ")));
    }
    if let Some(v) = json(swift.join("RECOVERED_STRINGS.json")) {
        let models: Vec<&str> = v["ai"]["models"].as_array().into_iter().flatten().filter_map(|m| m["text"].as_str()).collect();
        let prompts = v["ai"]["prompts"].as_array().map_or(0, Vec::len);
        if !models.is_empty() {
            bits.push(format!("its code names the model(s) {}", models.join(", ")));
        }
        if prompts > 0 {
            bits.push(format!("it holds {prompts} instruction(s) to a model (RECOVERED_STRINGS.json → ai.prompts, with the functions using them)"));
        }
    }
    if let Some(v) = json(swift.join("RECOVERY_REPORT.json")) {
        let models: Vec<String> = v["resources"]["ml_models"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|m| format!("{} ({})", m["path"].as_str().unwrap_or("?"), m["format"].as_str().unwrap_or("?")))
            .collect();
        if !models.is_empty() {
            bits.push(format!("it carries {} on-device model(s): {} (RECOVERY_REPORT.json → resources.ml_models)", models.len(), models.join(", ")));
        }
    }
    if bits.is_empty() {
        return String::new();
    }
    format!(
        "- AI in the original: {}. The rebuild makes the same calls with the same models and instructions, and keeps the on-device \
models as they are; keys come from the person, never from the capture.\n",
        bits.join("; ")
    )
}

/// A short line from RevIn's recovery report.
fn report_line(dir: &Path) -> String {
    let Ok(raw) = std::fs::read(dir.join("RECOVERY_REPORT.json")) else { return String::new() };
    let Ok(v) = serde_json::from_slice::<Value>(&raw) else { return String::new() };
    let s = &v["summary"];
    let n = |k: &str| s[k].as_u64().unwrap_or(0);
    let modules = s["modules"].as_array().map_or(0, Vec::len);
    format!(
        "{} types in {modules} modules, {} stored properties, {} enum cases, {} conformances.",
        n("types"),
        n("stored_properties"),
        n("enum_cases"),
        n("conformances")
    )
}

/// A `network.har` from web_site_capture or web_page_states_capture somewhere in the capture (its
/// pages, routes and opened states), RevIn's own output aside.
fn has_network_har(dir: &Path, depth: u32) -> bool {
    if dir.join(craft_anything_engine::tools::website_tools::NETWORK_HAR).is_file() {
        return true;
    }
    depth < 3
        && std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .any(|e| e.file_name() != REVIN_DIR && e.path().is_dir() && has_network_har(&e.path(), depth + 1))
}

/// The brief's line on a website's API (RevIn's `API_REPORT.json` in `dir`), if RevIn read one.
/// The themes of a `REVIEWS_REPORT.json`: (label, count, thin), strongest first.
fn review_themes(v: &Value) -> Vec<(String, u64, bool)> {
    v["themes"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter(|t| !t["only_older_versions"].as_bool().unwrap_or(false))
                .map(|t| (t["label"].as_str().unwrap_or_default().to_string(), t["count"].as_u64().unwrap_or(0), t["thin"].as_bool().unwrap_or(true)))
                .collect()
        })
        .unwrap_or_default()
}

/// Where the builder writes the reviews it reads in the browser, under [`REVIEWS_DIR`].
pub(super) const COLLECTED_CSV: &str = "collected.csv";
/// The audit's report, in the project folder.
pub(super) const AUDIT_FILE: &str = "AUDIT.md";

/// What the builder does in the improvement audit (a step of its own, after the rebuild works and
/// the person said yes): read what the original's users and its competitors' users say, write
/// AUDIT.md, ask which improvements to make. `capture`: the study's folder (RevIn's reports may be
/// there); `site`: a website or SaaS rather than an app.
pub(crate) fn audit_prompt(capture: &Path, site: bool) -> String {
    let reviews = capture.join(REVIN_DIR).join(REVIEWS_DIR);
    let v: Option<Value> = std::fs::read(reviews.join("REVIEWS_REPORT.json")).ok().and_then(|b| serde_json::from_slice(&b).ok());
    let n = v.as_ref().map_or(0, |v| v["summary"]["reviews"].as_u64().unwrap_or(0));
    let app_id = v.as_ref().and_then(|v| v["app"]["id"].as_str().map(str::to_string));
    let mut read = Vec::new();
    if n > 0 {
        read.push(format!("{n} App Store review(s) of the original, ranked, in capture/{REVIN_DIR}/{REVIEWS_DIR}/REVIEWS.md"));
    }
    if capture.join(REVIN_DIR).join(COMPETITORS_DIR).join("COMPETITORS.md").is_file() {
        read.push(format!(
            "its competitors compared (ratings, complaints per 100 reviews, praise, features) in capture/{REVIN_DIR}/{COMPETITORS_DIR}/COMPETITORS.md"
        ));
    }
    let pages = if site {
        "the product's pages on review sites (G2, Capterra, Trustpilot), its app store pages if it has apps, and threads about it on Reddit and Hacker News"
    } else {
        "its Google Play page if it has one, its App Store page, and threads about it on Reddit and forums"
    };
    let input = app_id.map_or_else(String::new, |id| format!(", input {id}"));
    let thing = if site { "site" } else { "app" };
    format!(
        "Improvement audit. The rebuild works and the person asked for this: find out what would make it better than the original, from \
what real users say. Don't change the {thing} in this step.\n\n\
1. {already}Read more of the original's public reviews in the browser (web_site_open on each page, then web_page_show; or your own web \
tools): {pages}. Copy every review you read as one row of capture/{REVIN_DIR}/{REVIEWS_DIR}/{COLLECTED_CSV} with the header \
source,url,date,rating,text: the text exactly as written, the review's own link or its page's, the date and stars as shown. Never write a \
row you didn't read, and leave reviewers' names out. Low ratings and recent ones first, about 100 in all, at a person's pace: no bulk \
downloading, nothing behind a sign-in. Then call revin_app_reviews with output capture/{REVIN_DIR}/{REVIEWS_DIR}, csv \
capture/{REVIN_DIR}/{REVIEWS_DIR}/{COLLECTED_CSV}{input}, and read the REVIEWS.md it writes.\n\
2. {competitors}\n\
3. Write {AUDIT_FILE} in the project folder, in plain words: what the original's users complain about most (each with how many \
reviews and two or three quotes with links), what they ask for, where competitors do better or offer more (with links), and a ranked \
list of improvements for this {thing}: for each, what to change, why (the evidence above), and its size (small, medium, large). Fixes \
for what users hate come before new features.{local_ai} Only what you read; say how many reviews it rests on, and mark a point that rests on \
fewer than three as thin. Never put reviewers' words or names in the {thing} itself.\n\
4. Ask the person with core_person_ask which improvements to make (the list's items as choices, and a typed answer allowed). Make only \
the ones they pick, keeping what already works and what the checks compare; if they pick none, stop.",
        already = if read.is_empty() { String::new() } else { format!("Already read for you: {}. ", read.join("; ")) },
        local_ai = {
            let services = ai_services(&[capture.join(REVIN_DIR).join(DYNAMIC_DIR).join(API_DIR), capture.join(REVIN_DIR).join(API_DIR)]);
            if services.is_empty() {
                String::new()
            } else {
                format!(
                    " The original calls a cloud AI service ({}): one possible item is a local model in its place (RevIn's revin_train_task \
teaches the offline model this one task from examples the person provides and serves the same OpenAI-style chat API on this Mac, model name default_model); size large, \
and only with examples the person may use, never ones collected from that service's answers.",
                    services.join(", ")
                )
            }
        },
        competitors = if site || !capture.join(REVIN_DIR).join(COMPETITORS_DIR).join("COMPETITORS.md").is_file() {
            format!(
                "Find 3 to 5 {} people pick instead (review sites' and stores' \"alternatives to\" pages, searches like \"<name> alternatives\") and, for each, read its rating and number of reviews as shown, what its users praise and complain about in their own words, and what it offers that the original doesn't, from its own pages; keep the links.",
                if site { "products" } else { "apps" }
            )
        } else {
            "The competitors are compared above; open the store pages of the two or three that matter most if you need more than COMPETITORS.md says."
                .to_string()
        }
    )
}

pub(crate) fn site_api_brief(dir: &Path) -> Option<String> {
    let v: Value = serde_json::from_slice(&std::fs::read(dir.join("API_REPORT.json")).ok()?).ok()?;
    let s = &v["summary"];
    let own = s["own_endpoints"].as_u64().unwrap_or(0);
    if own == 0 {
        return None;
    }
    let auth = v["auth"].as_array().map(|a| a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join("; ")).unwrap_or_default();
    Some(format!(
        "While its pages opened, the site talked to its own API: {own} endpoint(s), {} with a response schema{}. \
capture/{REVIN_DIR}/{API_DIR}/ describes it (API.md to read, openapi.json and API_REPORT.json for the paths, parameters and JSON shapes; \
structure only, no values{}). Build the same calls with the same shapes; where the build can't reach that service, \
serve the same shapes from a local stand-in rather than inventing others. Its from_code part lists what the site's own code \
can call beyond that (GraphQL operations and API addresses found in its JavaScript, not observed): use it to name and \
shape the actions the pages didn't show, never as proof that a call happened.{}",
        s["with_response_schema"].as_u64().unwrap_or(0),
        if auth.is_empty() { String::new() } else { format!(", auth: {auth}") },
        if dir.join("api_client.py").exists() { "; api_client.py is a client of exactly those calls" } else { "" },
        {
            let services = ai_services(&[dir.to_path_buf()]);
            if services.is_empty() {
                String::new()
            } else {
                format!(" It also calls AI services: {} (API.md → AI services); make the same calls, with the person's own key.", services.join(", "))
            }
        }
    ))
}

/// The notes' line on RevIn's comparison with competitors in `dir`; `error` when the call failed.
fn competitors_line(dir: &Path, error: Option<String>) -> String {
    let v: Option<Value> = std::fs::read(dir.join("COMPETITORS_REPORT.json")).ok().and_then(|b| serde_json::from_slice(&b).ok());
    let names: Vec<String> = v
        .as_ref()
        .and_then(|v| v["competitors"].as_array())
        .map(|a| a.iter().filter_map(|c| c["name"].as_str().map(str::to_string)).collect())
        .unwrap_or_default();
    if names.is_empty() {
        let why = v.as_ref().and_then(|v| v["error"].as_str().map(str::to_string)).or(error).unwrap_or_else(|| "none were found".into());
        return format!("- Its competitors couldn't be compared ({why}).\n");
    }
    let worse: Vec<String> = v
        .as_ref()
        .and_then(|v| v["comparison"]["worse"].as_array())
        .map(|a| a.iter().filter_map(|w| w["label"].as_str().map(str::to_string)).collect())
        .unwrap_or_default();
    format!(
        "- Compared with {} competitor(s) ({}) in capture/{REVIN_DIR}/{COMPETITORS_DIR}/COMPETITORS.md{}.\n",
        names.len(),
        names.join(", "),
        if worse.is_empty() { String::new() } else { format!("; its users complain more than theirs about {}", worse.join(", ")) }
    )
}

/// The notes' line on RevIn's reading of the reviews in `dir`; `error` when the call failed.
fn reviews_line(dir: &Path, error: Option<String>) -> String {
    let v: Option<Value> = std::fs::read(dir.join("REVIEWS_REPORT.json")).ok().and_then(|b| serde_json::from_slice(&b).ok());
    let n = v.as_ref().map_or(0, |v| v["summary"]["reviews"].as_u64().unwrap_or(0));
    match v {
        Some(v) if n > 0 => {
            let themes: Vec<String> = review_themes(&v).iter().take(4).map(|(l, c, thin)| format!("{l} {c}{}", if *thin { " (thin)" } else { "" })).collect();
            format!(
                "- What its users say: {n} App Store review(s) read into capture/{REVIN_DIR}/{REVIEWS_DIR}/ (REVIEWS.md){}.\n",
                if themes.is_empty() { String::new() } else { format!("; complaints: {}", themes.join(", ")) }
            )
        }
        v => {
            let why = v.as_ref().and_then(|v| v["error"].as_str().map(str::to_string)).or(error).unwrap_or_else(|| "none were found".into());
            format!("- Its users' App Store reviews couldn't be read ({why}); the builder reads its review pages in the browser.\n")
        }
    }
}

impl Worker {
    /// The improvement audit's research RevIn does at once, for an app with an App Store page: its
    /// reviews and its competitors, into the capture's RevIn folder (the builder reads more in the
    /// browser). Returns the feed's lines; a failure is said there, never fatal.
    pub(super) fn audit_research(&mut self, ws: &mut Workspace, app: Option<&Path>) -> Result<String, ToolError> {
        let dir = ws.capture_dir().join(REVIN_DIR).join(REVIEWS_DIR);
        std::fs::create_dir_all(&dir).map_err(|e| ToolError::io(dir.display(), e))?;
        let Some(app) = app.filter(|_| self.engine.registry().get(REVIEWS_TOOL).is_some()) else { return Ok(String::new()) };
        self.step(ws, Step::Check, Status::Checking, "RevIn is reading what the original's users say in its App Store reviews…")?;
        let called = self.call(REVIEWS_TOOL, json!({"input": app.display().to_string(), "output": dir.display().to_string()}));
        let mut line = reviews_line(&dir, called.err().map(|e| e.message));
        if self.engine.registry().get(COMPETITORS_TOOL).is_some() {
            self.step(ws, Step::Check, Status::Checking, "RevIn is comparing the original with the apps people pick instead…")?;
            let dir = ws.capture_dir().join(REVIN_DIR).join(COMPETITORS_DIR);
            let called = self.call(COMPETITORS_TOOL, json!({"input": app.display().to_string(), "output": dir.display().to_string()}));
            line.push_str(&competitors_line(&dir, called.err().map(|e| e.message)));
        }
        Ok(line)
    }

    /// A website's (or SaaS's) API, from the requests its pages made while captured (the
    /// `network.har` files web_site_capture wrote): RevIn's reverse-api, when the module is
    /// installed. A failure is said in the feed, never fatal.
    pub(super) fn revin_site_api(&mut self, ws: &mut Workspace) -> Result<(), ToolError> {
        if self.engine.registry().get(API_TOOL).is_none() {
            return Ok(());
        }
        let capture = ws.capture_dir();
        if !has_network_har(&capture, 0) {
            return Ok(());
        }
        self.step(ws, Step::Study, Status::Inspecting, "RevIn is reading the API the site talked to…")?;
        let out = capture.join(REVIN_DIR).join(API_DIR);
        if out.exists() {
            std::fs::remove_dir_all(&out).map_err(|e| ToolError::io(out.display(), e))?;
        }
        // The site's own code (capture/**/scripts) adds what it can call beyond what it did, and
        // the code it names but loads later (its other pages' operations), within a budget.
        let params = json!({"input": capture.display().to_string(), "output": out.display().to_string(), "client": true,
            "scripts": capture.display().to_string(), "fetch_code": FETCH_CODE});
        if let Err(e) = self.call(API_TOOL, params) {
            self.step(ws, Step::Study, Status::Inspecting, &format!("RevIn couldn't read the site's API: {}", e.message))?;
        }
        Ok(())
    }

    /// Deep-mode study of a local target with RevIn, when it's installed and the target is one it
    /// reads. Returns the notes' section (empty when RevIn has nothing to do here). A RevIn failure
    /// is said in the notes, never fatal: the builder still has Craft's own tools.
    pub(super) fn revin_study(&mut self, ws: &mut Workspace, path: &Path, program: &Path) -> Result<String, ToolError> {
        let has = |id: &str| self.engine.registry().get(id).is_some();
        let apple = has(SWIFT_TOOL) && (is_apple(path) || is_apple(program));
        let apks = if has(ANDROID_TOOL) { android_packages(path) } else { Vec::new() };
        let simulator = has(SIMULATOR_TOOL);
        if !apple && apks.is_empty() {
            return Ok(String::new());
        }
        let out = ws.capture_dir().join(REVIN_DIR);
        if out.exists() {
            std::fs::remove_dir_all(&out).map_err(|e| ToolError::io(out.display(), e))?;
        }
        std::fs::create_dir_all(&out).map_err(|e| ToolError::io(out.display(), e))?;
        let mut notes = String::from(
            "\n## RevIn\n\nRevIn read what it reads best (Swift metadata, names, Kotlin declarations); Craft's tools cover the rest. See the brief for who answers what.\n",
        );
        if apple {
            self.step(ws, Step::Study, Status::Inspecting, "RevIn is recovering the app's Swift types, names and strings…")?;
            let dir = out.join("swift");
            let input = if is_apple(path) { path } else { program };
            // RevIn builds what it recovered and heals compile errors, so the package can be the
            // rebuild's starting point (about 20 s on a real app).
            match self.call(SWIFT_TOOL, json!({"input": input.display().to_string(), "output": dir.display().to_string()})) {
                Ok(_) => {
                    let builds = recovered_builds(&dir);
                    notes.push_str(&format!(
                        "\n- Swift: capture/{REVIN_DIR}/swift/ (Sources/, RECOVERY_REPORT.json, RECOVERED_STRINGS.json). {} {}\n",
                        report_line(&dir),
                        if builds { "The recovered package builds." } else { "The recovered package doesn't build as it is." }
                    ));
                    if ws.manifest.stack == SWIFT_STACK {
                        // The original's functions as Swift, when the person turned it on: the
                        // rebuild then starts from them instead of from declarations alone.
                        let logic = if self.engine.session().settings.revin_logic { self.revin_logic(ws, input, &out, &mut notes)? } else { None };
                        let from = logic.or(builds.then(|| dir.clone()));
                        match from.map(|from| seed(&from, &ws.app_dir())) {
                            Some(Ok(true)) => notes.push_str(&format!("- The rebuild starts from it: copied to app/{RECOVERED_DIR}/.\n")),
                            Some(Ok(false)) => notes.push_str(&format!("- app/{RECOVERED_DIR}/ is already there and is kept.\n")),
                            Some(Err(e)) => notes.push_str(&format!("- It couldn't be copied to app/{RECOVERED_DIR}/ ({e}).\n")),
                            None => {}
                        }
                    }
                }
                Err(e) => notes.push_str(&format!("\n- Swift: RevIn couldn't recover it ({}).\n", e.message)),
            }
        }
        // The original running: its screens are the pictures the build is checked against.
        let runtime = self.engine.session().settings.runtime_study;
        if apple && runtime && simulator {
            self.step(ws, Step::Study, Status::Inspecting, "RevIn is running the original in the iOS Simulator to photograph its screens…")?;
            let dir = out.join(DYNAMIC_DIR);
            let input = if is_apple(path) { path } else { program };
            match self.call(SIMULATOR_TOOL, json!({"input": input.display().to_string(), "output": dir.display().to_string(), "seconds": 60})) {
                Ok(_) => {
                    let n = original_screens(&ws.capture_dir()).len();
                    notes.push_str(&format!(
                        "- The original running in the iOS Simulator: {n} screen(s) in capture/{REVIN_DIR}/{DYNAMIC_DIR}/screen_NN.png, its UI tree per screen in probe/, its log and URLs. The build is checked against these screens.\n"
                    ));
                    notes.push_str(&dynamic_line(&dir));
                }
                Err(e) => {
                    notes.push_str(&format!("- The original couldn't be run in the Simulator ({}), so the build isn't compared with its screens.\n", e.message))
                }
            }
        }
        for apk in apks {
            let name = apk.file_stem().map_or_else(|| "package".to_string(), |s| s.to_string_lossy().to_string());
            self.step(ws, Step::Study, Status::Inspecting, &format!("RevIn is reading the Kotlin declarations of {name}…"))?;
            let dir = out.join("android").join(&name);
            match self.call(ANDROID_TOOL, json!({"input": apk.display().to_string(), "output": dir.display().to_string(), "no_verify": true})) {
                Ok(_) => notes.push_str(&format!(
                    "- Android package {}: Kotlin declarations in capture/{REVIN_DIR}/android/{name}/ (bodies: read them with android_method_show).\n",
                    apk.display()
                )),
                Err(e) => notes.push_str(&format!("- Android package {}: RevIn couldn't read it ({}).\n", apk.display(), e.message)),
            }
        }
        if apple {
            notes.push_str(&ai_line(&out.join("swift"), &[out.join(DYNAMIC_DIR).join(API_DIR)]));
        }
        Ok(notes)
    }
}

impl Worker {
    /// RevIn rewrites the original's functions as Swift (Ghidra's pseudocode, through Claude Code)
    /// into `capture/revin/logic`. Returns that folder when the package with them builds.
    fn revin_logic(&mut self, ws: &mut Workspace, input: &Path, out: &Path, notes: &mut String) -> Result<Option<PathBuf>, ToolError> {
        self.step(ws, Step::Study, Status::Inspecting, "RevIn is rewriting the original's functions as Swift (this can take an hour or more)…")?;
        let dir = out.join(LOGIC_DIR);
        let params = json!({
            "input": input.display().to_string(),
            "output": dir.display().to_string(),
            "no_extras": true,
            "logic": true,
            "logic_backend": "claude",
            "logic_max_usd": LOGIC_BUDGET_USD,
        });
        // RevIn exits with an error when the package doesn't build; its report still says what it did.
        let called = self.call(SWIFT_TOOL, params);
        let Some(logic) = logic_report(&dir) else {
            let why = called.err().map_or_else(|| "it wrote no report".to_string(), |e| e.message);
            notes.push_str(&format!("- RevIn couldn't rewrite the original's functions ({why}).\n"));
            return Ok(None);
        };
        notes.push_str(&format!(
            "- RevIn rewrote {} of the original's functions as Swift in capture/{REVIN_DIR}/{LOGIC_DIR}/Sources/*/Logic/ (each marked `// RevIn-fn:`); {} didn't compile and are stubs. It cost about ${:.2}. {}\n",
            logic.members,
            logic.stubbed,
            logic.cost_usd,
            if logic.builds { "That package builds, so the rebuild starts from it." } else { "That package doesn't build, so the rebuild starts from the declarations; read the functions from there." }
        ));
        if logic.parity_measured > 0 {
            notes.push_str(&format!(
                "- RevIn compared {} compiled function(s) with the original's machine code: {} call other functions or use other strings than the original does. LOGIC_REPORT.json → functions[].machine names them (missing_calls, extra_calls): fix those first.\n",
                logic.parity_measured, logic.parity_differs
            ));
        }
        Ok(logic.builds.then_some(dir))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_audit_reads_reviews_and_competitors_then_asks_before_changing_anything() {
        let d = tempfile::tempdir().unwrap();
        // A website: the builder reads review sites and finds the alternatives itself.
        let site = audit_prompt(d.path(), true);
        assert!(site.contains("G2, Capterra, Trustpilot") && site.contains("capture/revin/reviews/collected.csv"), "{site}");
        assert!(
            site.contains("source,url,date,rating,text") && site.contains("exactly as written") && site.contains("Never write a row you didn't read"),
            "{site}"
        );
        assert!(site.contains("revin_app_reviews") && !site.contains(", input "), "{site}");
        assert!(site.contains("alternatives to") && site.contains("products people pick instead"), "{site}");
        assert!(site.contains("Write AUDIT.md") && site.contains("core_person_ask") && site.contains("Make only the ones they pick"), "{site}");
        assert!(site.contains("Don't change the site in this step"), "{site}");
        // An app whose reviews and competitors RevIn already read.
        let dir = d.path().join(REVIN_DIR).join(REVIEWS_DIR);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("REVIEWS_REPORT.json"), r#"{"summary": {"reviews": 0}, "themes": []}"#).unwrap();
        assert!(reviews_line(&dir, None).contains("couldn't be read"));
        std::fs::write(
            dir.join("REVIEWS_REPORT.json"),
            r#"{"app": {"id": "42"}, "summary": {"reviews": 120},
               "themes": [{"label": "Bugs and crashes", "count": 14, "thin": false},
                          {"label": "Ads and notifications", "count": 9, "thin": false, "only_older_versions": true},
                          {"label": "Privacy", "count": 2, "thin": true}]}"#,
        )
        .unwrap();
        let comp = d.path().join(REVIN_DIR).join(COMPETITORS_DIR);
        assert!(competitors_line(&comp, Some("offline".into())).contains("couldn't be compared (offline)"));
        std::fs::create_dir_all(&comp).unwrap();
        std::fs::write(comp.join("COMPETITORS.md"), "# x").unwrap();
        std::fs::write(
            comp.join("COMPETITORS_REPORT.json"),
            r#"{"competitors": [{"name": "Sprout"}, {"name": "Fern"}], "comparison": {"worse": [{"label": "Price"}]}}"#,
        )
        .unwrap();
        let app = audit_prompt(d.path(), false);
        assert!(app.contains("Already read for you: 120 App Store review(s)") && app.contains("COMPETITORS.md"), "{app}");
        assert!(app.contains(", input 42") && app.contains("Google Play"), "{app}");
        assert!(app.contains("The competitors are compared above"), "{app}");
        let line = reviews_line(&dir, None);
        assert!(line.contains("120 App Store review(s)") && line.contains("Privacy 2 (thin)") && !line.contains("Ads and notifications"), "{line}");
        let line = competitors_line(&comp, None);
        assert!(line.contains("2 competitor(s) (Sprout, Fern)") && line.contains("about Price"), "{line}");
    }

    #[test]
    fn apple_targets_and_nested_android_packages_are_found() {
        let d = tempfile::tempdir().unwrap();
        let app = d.path().join("Muse.app");
        std::fs::create_dir_all(app.join("Watch/Inner.app")).unwrap();
        std::fs::write(app.join("Muse"), [0xcf, 0xfa, 0xed, 0xfe, 0, 0]).unwrap();
        std::fs::write(app.join("pointer.apk"), b"PK").unwrap();
        std::fs::write(app.join("Watch/Inner.app/side.apk"), b"PK").unwrap();
        std::fs::write(d.path().join("notes.txt"), b"hello").unwrap();
        assert!(is_apple(&app) && is_apple(&app.join("Muse")) && !is_apple(&d.path().join("notes.txt")));
        let apks = android_packages(&app);
        assert_eq!(apks.len(), 2, "{apks:?}");
        assert_eq!(android_packages(&app.join("pointer.apk")), vec![app.join("pointer.apk")]);
        assert!(android_packages(&d.path().join("notes.txt")).is_empty());
    }

    #[test]
    fn the_originals_screens_are_found_in_order_and_other_files_are_not() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path().join(REVIN_DIR).join(DYNAMIC_DIR);
        std::fs::create_dir_all(dir.join("probe")).unwrap();
        for f in ["screen_01.png", "screen_00.png", "app.log", "probe/ui_0.json", "notes.png"] {
            std::fs::write(dir.join(f), b"x").unwrap();
        }
        let screens = original_screens(d.path());
        assert_eq!(screens, vec![dir.join("screen_00.png"), dir.join("screen_01.png")]);
        assert!(original_screens(&d.path().join("missing")).is_empty());
    }

    #[test]
    fn the_report_line_counts_what_revin_recovered() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(
            d.path().join("RECOVERY_REPORT.json"),
            br#"{"summary": {"types": 205, "modules": ["A", "B"], "stored_properties": 563, "enum_cases": 255, "conformances": 380}}"#,
        )
        .unwrap();
        let line = report_line(d.path());
        assert!(line.contains("205 types in 2 modules") && line.contains("380 conformances"), "{line}");
        assert!(report_line(&d.path().join("missing")).is_empty());
    }

    #[test]
    fn a_package_that_builds_seeds_the_app_once_and_the_builders_work_is_kept() {
        let d = tempfile::tempdir().unwrap();
        let (rec, app) = (d.path().join("swift"), d.path().join("app"));
        std::fs::create_dir_all(rec.join("Sources/Kit")).unwrap();
        std::fs::create_dir_all(&app).unwrap();
        std::fs::write(rec.join("Package.swift"), b"// pkg").unwrap();
        std::fs::write(rec.join("Sources/Kit/A.swift"), b"struct A {}").unwrap();
        std::fs::write(rec.join("RECOVERY_REPORT.json"), br#"{"build": {"ok": false}}"#).unwrap();
        assert!(!recovered_builds(&rec) && !recovered_builds(&d.path().join("missing")));
        std::fs::write(rec.join("RECOVERY_REPORT.json"), br#"{"build": {"ok": true}}"#).unwrap();
        assert!(recovered_builds(&rec));

        assert!(seed(&rec, &app).unwrap() && seeded(&app));
        let kit = app.join(RECOVERED_DIR).join("Sources/Kit/A.swift");
        assert!(kit.is_file() && !app.join(RECOVERED_DIR).join("RECOVERY_REPORT.json").exists());
        // The builder gave A its behaviour; a second study doesn't undo it.
        std::fs::write(&kit, b"struct A { func go() {} }").unwrap();
        assert!(!seed(&rec, &app).unwrap());
        assert_eq!(std::fs::read(&kit).unwrap(), b"struct A { func go() {} }");
    }

    #[test]
    fn the_logic_report_says_whether_the_rewritten_package_builds() {
        let d = tempfile::tempdir().unwrap();
        assert!(logic_report(d.path()).is_none(), "no report, no logic");
        std::fs::write(d.path().join("LOGIC_REPORT.json"), br#"{"build_ok": false, "members": 40, "stubbed": 9, "cost_usd": 1.5}"#).unwrap();
        let failed = logic_report(d.path()).unwrap();
        assert!(!failed.builds && failed.stubbed < failed.members);
        std::fs::write(
            d.path().join("LOGIC_REPORT.json"),
            br#"{"build_ok": true, "members": 40, "machine_parity": {"measured": 30, "mean": 0.7, "differs": 6}}"#,
        )
        .unwrap();
        let built = logic_report(d.path()).unwrap();
        assert!(built.builds && built.parity_differs < built.parity_measured, "{built:?}");
    }

    #[test]
    fn the_probe_line_says_what_was_pressed_and_kept() {
        let d = tempfile::tempdir().unwrap();
        assert!(dynamic_line(d.path()).is_empty());
        std::fs::write(
            d.path().join("DYNAMIC_REPORT.json"),
            br#"{"taps_summary": {"pressed": 13, "skipped": 3}, "network": {"requests": 0}, "app_data": {"defaults_keys": 4, "files_written": 5}}"#,
        )
        .unwrap();
        let line = dynamic_line(d.path());
        assert!(line.contains("pressed 13") && line.contains("4 UserDefaults") && line.contains("0 request"), "{line}");
    }

    #[test]
    fn the_apps_api_is_named_when_revin_read_one() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(
            d.path().join("DYNAMIC_REPORT.json"),
            br#"{"network": {"requests": 8, "api": {"endpoints": 2, "with_response_schema": 1, "report": "api/API_REPORT.json"}}}"#,
        )
        .unwrap();
        let line = dynamic_line(d.path());
        assert!(line.contains("2 endpoint(s) of its own, 1 with a response schema (api/API_REPORT.json"), "{line}");
        assert!(ROUTING_BRIEF.contains("capture/revin/dynamic/api/"));
        assert!(ROUTING_BRIEF.contains("capture/revin/swift/Interface/"));
    }

    #[test]
    fn a_sites_api_reaches_the_brief_only_when_it_has_endpoints_of_its_own() {
        let d = tempfile::tempdir().unwrap();
        assert!(site_api_brief(d.path()).is_none());
        std::fs::write(d.path().join("API_REPORT.json"), br#"{"summary": {"own_endpoints": 0}, "auth": []}"#).unwrap();
        assert!(site_api_brief(d.path()).is_none());
        std::fs::write(
            d.path().join("API_REPORT.json"),
            br#"{"summary": {"own_endpoints": 5, "with_response_schema": 4}, "auth": ["bearer token (Authorization: Bearer)", "cookie session"]}"#,
        )
        .unwrap();
        std::fs::write(d.path().join("api_client.py"), b"").unwrap();
        let line = site_api_brief(d.path()).unwrap();
        assert!(line.contains("5 endpoint(s), 4 with a response schema, auth: bearer token (Authorization: Bearer); cookie session"), "{line}");
        assert!(line.contains("capture/revin/api/") && line.contains("api_client.py"), "{line}");
    }

    #[test]
    fn the_ai_in_the_original_reaches_the_notes_and_the_audit() {
        let d = tempfile::tempdir().unwrap();
        let swift = d.path().join("swift");
        let api = d.path().join("api");
        std::fs::create_dir_all(&swift).unwrap();
        std::fs::create_dir_all(&api).unwrap();
        assert!(ai_line(&swift, &[api.clone()]).is_empty());
        std::fs::write(
            api.join("API_REPORT.json"),
            br#"{"ai": [{"provider": "openai", "kind": "text_to_speech", "streaming": false},
                        {"provider": "openai", "kind": "chat", "streaming": true},
                        {"provider": "ollama", "kind": "model_list", "streaming": false}]}"#,
        )
        .unwrap();
        std::fs::write(
            swift.join("RECOVERED_STRINGS.json"),
            br#"{"ai": {"models": [{"text": "gpt-4o-mini-tts"}], "prompts": [{"text": "Speak naturally"}]}}"#,
        )
        .unwrap();
        std::fs::write(swift.join("RECOVERY_REPORT.json"), br#"{"resources": {"ml_models": [{"path": "Plants.mlmodelc", "format": "coreml-compiled"}]}}"#)
            .unwrap();
        let line = ai_line(&swift, &[api.clone()]);
        assert!(line.contains("openai text to speech, openai chat (streaming)"), "{line}");
        assert!(!line.contains("model list"), "{line}");
        assert!(line.contains("gpt-4o-mini-tts") && line.contains("1 instruction(s)") && line.contains("Plants.mlmodelc (coreml-compiled)"), "{line}");
        // the audit offers a local model only when the original calls a cloud AI service
        let capture = d.path().join("capture");
        assert!(!audit_prompt(&capture, false).contains("revin_train_task"));
        let dynamic_api = capture.join(REVIN_DIR).join(DYNAMIC_DIR).join(API_DIR);
        std::fs::create_dir_all(&dynamic_api).unwrap();
        std::fs::copy(api.join("API_REPORT.json"), dynamic_api.join("API_REPORT.json")).unwrap();
        let audit = audit_prompt(&capture, false);
        assert!(audit.contains("revin_train_task") && audit.contains("never ones collected from that service's answers"), "{audit}");
    }
}
