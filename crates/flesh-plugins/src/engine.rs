//! The side of the plugin: V8, and nothing else of the program.

use std::{
    borrow::Cow,
    cell::RefCell,
    collections::HashMap,
    io::{BufRead, Write},
    path::{Path, PathBuf},
    process::ExitCode,
    rc::Rc,
    sync::mpsc::{Receiver, Sender},
};

use deno_ast::{MediaType, ParseParams, SourceMapOption};
use deno_core::{
    JsRuntime, ModuleLoadOptions, ModuleLoadReferrer, ModuleLoadResponse, ModuleLoader,
    ModuleSource, ModuleSourceCode, ModuleSpecifier, ModuleType, OpState, PollEventLoopOptions,
    ResolutionKind, RuntimeOptions, error::ModuleLoaderError, extension, op2, resolve_import, v8,
};
use deno_error::JsErrorBox;

/// The word that makes the program a plugin's process instead of the app.
pub const HOST_FLAG: &str = "--plugin-host";
/// The most memory that a plugin gets, in bytes.
const MEMORY: usize = 512 << 20;

const SDK: &str = include_str!("../sdk/flesh-carver.ts");
const BOOT: &str = "flesh:boot";

pub(crate) enum Line {
    Pipe,
    Threads(Receiver<String>, Sender<String>),
}

#[op2]
#[string]
fn op_next(state: &mut OpState) -> Result<String, JsErrorBox> {
    let text = match state.borrow::<Line>() {
        Line::Pipe => {
            let mut text = String::new();
            let read = std::io::stdin().lock().read_line(&mut text);
            read.ok().filter(|n| *n > 0).map(|_| text)
        }
        Line::Threads(from, _) => from.recv().ok(),
    };
    text.ok_or_else(|| JsErrorBox::generic("Flesh Carver is gone"))
}

#[op2(fast)]
fn op_send(state: &mut OpState, #[string] text: &str) -> Result<(), JsErrorBox> {
    let gone = || JsErrorBox::generic("Flesh Carver is gone");
    match state.borrow::<Line>() {
        Line::Pipe => {
            let mut out = std::io::stdout().lock();
            let whole = format!("{text}\n");
            out.write_all(whole.as_bytes())
                .and_then(|()| out.flush())
                .map_err(|_| gone())
        }
        Line::Threads(_, to) => to.send(text.to_owned()).map_err(|_| gone()),
    }
}

extension!(plugin_ops, ops = [op_next, op_send], options = { line: Line }, state = |state, options| {
    state.put(options.line);
});

/// Finds a plugin's own files, those of the plugins it needs, and what Flesh Carver gives it.
/// Nothing else can be imported.
struct Loader {
    folder: PathBuf,
    maps: RefCell<HashMap<String, Vec<u8>>>,
}

impl Loader {
    fn read(&self, at: &ModuleSpecifier) -> Result<ModuleSource, ModuleLoaderError> {
        let (text, kind) = if at.as_str() == "flesh:carver" {
            (SDK.to_owned(), MediaType::TypeScript)
        } else {
            let path = at.to_file_path();
            let path = path.map_err(|()| JsErrorBox::generic(format!("cannot import {at}")))?;
            let real = path.canonicalize().map_err(JsErrorBox::from_err)?;
            let home = self.folder.canonicalize().map_err(JsErrorBox::from_err)?;
            if !real.starts_with(&home) {
                let problem = format!("{} is not in the plugin's folder", path.display());
                return Err(JsErrorBox::generic(problem));
            }
            let text = std::fs::read_to_string(&real).map_err(JsErrorBox::from_err)?;
            (text, MediaType::from_path(&real))
        };
        let parsed = deno_ast::parse_module(ParseParams {
            specifier: at.clone(),
            text: text.into(),
            media_type: kind,
            capture_tokens: false,
            scope_analysis: false,
            maybe_syntax: None,
        });
        let made = parsed.map_err(JsErrorBox::from_err)?.transpile(
            &deno_ast::TranspileOptions::default(),
            &deno_ast::TranspileModuleOptions { module_kind: None },
            &deno_ast::EmitOptions {
                source_map: SourceMapOption::Separate,
                inline_sources: true,
                ..Default::default()
            },
        );
        let made = made.map_err(JsErrorBox::from_err)?.into_source();
        if let Some(map) = made.source_map {
            self.maps
                .borrow_mut()
                .insert(at.to_string(), map.into_bytes());
        }
        let code = ModuleSourceCode::String(made.text.into());
        Ok(ModuleSource::new(ModuleType::JavaScript, code, at, None))
    }
}

impl ModuleLoader for Loader {
    fn resolve(
        &self,
        wanted: &str,
        from: &str,
        _: ResolutionKind,
    ) -> Result<ModuleSpecifier, ModuleLoaderError> {
        if wanted == "flesh-carver" {
            return ModuleSpecifier::parse("flesh:carver").map_err(JsErrorBox::from_err);
        }
        resolve_import(wanted, from).map_err(JsErrorBox::from_err)
    }

    fn load(
        &self,
        at: &ModuleSpecifier,
        _: Option<&ModuleLoadReferrer>,
        _: ModuleLoadOptions,
    ) -> ModuleLoadResponse {
        ModuleLoadResponse::Sync(self.read(at))
    }

    fn get_source_map(&self, at: &str) -> Option<Cow<'_, [u8]>> {
        self.maps.borrow().get(at).cloned().map(Cow::Owned)
    }
}

/// Runs a plugin until the other side hangs up.
pub(crate) fn run(main: &Path, line: Line) -> Result<(), String> {
    let folder = main.parent().unwrap_or(main).to_owned();
    let loader = Loader {
        folder,
        maps: RefCell::default(),
    };
    let tokio = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build();
    let tokio = tokio.map_err(|e| e.to_string())?;
    // V8 asks it for the time as soon as it tidies up, and dies without one.
    let _entered = tokio.enter();
    let mut runtime = JsRuntime::new(RuntimeOptions {
        module_loader: Some(Rc::new(loader)),
        extensions: vec![plugin_ops::init(line)],
        create_params: Some(v8::CreateParams::default().heap_limits(0, MEMORY)),
        ..Default::default()
    });
    let handle = runtime.v8_isolate().thread_safe_handle();
    runtime.add_near_heap_limit_callback(move |now, _| {
        handle.terminate_execution();
        // Room to get out of there.
        now + (64 << 20)
    });
    let main = ModuleSpecifier::from_file_path(main).map_err(|()| "no such file")?;
    // The first import takes Deno's own doors away before any of the plugin's code runs.
    let boot = format!(
        "import {{ serve }} from \"flesh-carver\";\nimport plugin from {:?};\nserve(plugin);",
        main.as_str()
    );
    let boot_at = ModuleSpecifier::parse(BOOT).map_err(|e| e.to_string())?;
    tokio.block_on(async {
        let id = runtime
            .load_main_es_module_from_code(&boot_at, boot)
            .await
            .map_err(|e| e.to_string())?;
        let done = runtime.mod_evaluate(id);
        let turned = runtime.run_event_loop(PollEventLoopOptions::default());
        turned.await.map_err(|e| e.to_string())?;
        done.await.map_err(|e| e.to_string())
    })
}

/// What ended a plugin, in words for a person.
pub(crate) fn fatal(error: &str) -> String {
    if error.contains("execution terminated") {
        return format!("It needed more than {} MB of memory.", MEMORY >> 20);
    }
    error.to_owned()
}

/// What the program does with [`HOST_FLAG`]. The file with the plugin's code comes after it.
pub fn serve(main: &Path) -> ExitCode {
    match run(main, Line::Pipe) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) if error.contains("Flesh Carver is gone") => ExitCode::SUCCESS,
        Err(error) => {
            println!(
                "{}",
                serde_json::json!({ "is": "gone", "why": fatal(&error) })
            );
            ExitCode::FAILURE
        }
    }
}
