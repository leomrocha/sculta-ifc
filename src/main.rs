use sculta_core::Scene;
use sculta_ifc::{
    annex_a_catalog, export_scene_ifc_with_data, express_wire_schema,
    model_data::{model_data_schema, parse_model_data},
};
use sculta_lang::{eval_script_typed, Dialect};

use std::ffi::OsStr;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::{AtomicU64, Ordering};

const USAGE: &str =
    "Usage: sculta-ifc export --script <model.sculta|-> --out <new.ifc>\n       sculta-ifc schema [--wire | --annex]";
static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

fn main() -> ExitCode {
    let mut args = std::env::args_os().skip(1);
    let cmd = args.next();
    if cmd.as_deref() == Some(OsStr::new("--help")) {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    if cmd.as_deref() == Some(OsStr::new("schema")) {
        let schema = match args.next() {
            None => model_data_schema(),
            Some(flag) if flag == "--wire" && args.next().is_none() => express_wire_schema(),
            Some(flag) if flag == "--annex" && args.next().is_none() => annex_a_catalog(),
            _ => {
                eprintln!("{USAGE}");
                return ExitCode::from(2);
            }
        };
        print!("{schema}");
        return ExitCode::SUCCESS;
    }
    if cmd.as_deref() != Some(OsStr::new("export")) {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    }

    match parse_args(args) {
        Ok(config) => match run(&config) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("ERR: {e}");
                ExitCode::FAILURE
            }
        },
        Err(e) => {
            eprintln!("ERR: {e}\n{USAGE}");
            ExitCode::from(2)
        }
    }
}

struct Config {
    script: PathBuf,
    out: PathBuf,
}

fn parse_args(mut args: impl Iterator<Item = std::ffi::OsString>) -> Result<Config, String> {
    let (mut script, mut out) = (None, None);
    while let Some(flag) = args.next() {
        let dest = match flag.to_str() {
            Some("--script") => &mut script,
            Some("--out") => &mut out,
            _ => return Err(format!("unknown option '{}'", flag.to_string_lossy())),
        };
        if dest.is_some() {
            return Err(format!("duplicate option '{}'", flag.to_string_lossy()));
        }
        let value = args
            .next()
            .filter(|value| !value.is_empty())
            .ok_or_else(|| format!("missing path for '{}'", flag.to_string_lossy()))?;
        *dest = Some(PathBuf::from(value));
    }
    let out = out.ok_or("missing --out")?;
    if !out
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("ifc"))
    {
        return Err("--out must end in .ifc".into());
    }
    Ok(Config {
        script: script.ok_or("missing --script")?,
        out,
    })
}

fn run(config: &Config) -> Result<(), String> {
    let cwd = std::env::current_dir().map_err(|e| format!("read working directory: {e}"))?;
    let output = cwd.join(&config.out);
    let mut scene = Scene::new();
    let script = if config.script == Path::new("-") {
        scene.allow_fs_import = false;
        let mut text = String::new();
        io::stdin()
            .lock()
            .read_to_string(&mut text)
            .map_err(|e| format!("read script from stdin: {e}"))?;
        text
    } else {
        let script = fs::canonicalize(&config.script)
            .map_err(|e| format!("resolve script '{}': {e}", config.script.display()))?;
        let content = fs::read_to_string(&script)
            .map_err(|e| format!("read script '{}': {e}", config.script.display()))?;
        let root = script
            .parent()
            .ok_or("script has no containing directory")?;
        // The CLI is single-threaded here. Resolve relative asset paths against the
        // model directory and restrict imports and symlinks to that directory.
        std::env::set_current_dir(root).map_err(|e| format!("open model directory: {e}"))?;
        scene.fs_import_root = Some(root.to_owned());
        content
    };
    let data = parse_model_data(&script).map_err(|e| e.to_string())?;
    eval_script_typed(&mut scene, Dialect::Pipe, &script)
        .map_err(|e| format!("script evaluation: {e}"))?;
    let filename = config.out.file_name().and_then(OsStr::to_str).unwrap_or("");
    let ifc = export_scene_ifc_with_data(&scene, &data, filename).map_err(|e| e.to_string())?;
    publish_new(&output, &ifc).map_err(|e| format!("write '{}': {e}", config.out.display()))
}

// The final name is published only after the staging file is complete and closed. A hard
// link in the same directory is atomic and never replaces an existing path, even if another
// process creates it after this process begins. On filesystems without links, fail closed.
fn publish_new(out: &Path, bytes: &[u8]) -> io::Result<()> {
    let parent = out
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let (stage, mut file) = make_stage(parent)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    drop(file);
    fs::hard_link(&stage.0, out)
}

struct Stage(PathBuf);

impl Drop for Stage {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn make_stage(parent: &Path) -> io::Result<(Stage, File)> {
    for _ in 0..64 {
        let serial = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = parent.join(format!(".sculta-ifc-{}-{serial}.tmp", std::process::id()));
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => return Ok((Stage(path), file)),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "no unused staging name found",
    ))
}
