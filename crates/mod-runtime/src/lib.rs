use serde::{Deserialize, Serialize};
use std::{
    fs::File,
    io::{Read, Write},
    path::Path,
};
use thiserror::Error;
use wasmtime::{
    Caller, Config, Engine, Linker, Module, Store, StoreLimits, StoreLimitsBuilder, TypedFunc,
};

const ABI: &str = "fps_v1";
const PACKAGE_FORMAT: &str = "fps-mod";
const PACKAGE_VERSION: u32 = 1;
const MODULE_BYTES: usize = 1024 * 1024;
const PACKAGE_BYTES: usize = 4 * MODULE_BYTES + 1024;
const WASM_MEMORY_BYTES: usize = 16 * 1024 * 1024;
const FUEL_PER_CALL: u64 = 100_000;

#[derive(Debug, Error)]
pub enum ModError {
    #[error("could not read or write the mod: {0}")]
    Io(#[from] std::io::Error),
    #[error("WebAssembly module failed: {0}")]
    Wasm(#[from] wasmtime::Error),
    #[error("mod {0} exceeds its size limit")]
    TooLarge(&'static str),
    #[error("invalid mod package: {0}")]
    PackageDecode(#[from] ron::error::SpannedError),
    #[error("could not serialize mod package: {0}")]
    PackageEncode(#[from] ron::Error),
    #[error("unsupported mod package format or version")]
    PackageVersion,
    #[error("mod package name must be between 1 and 120 bytes")]
    PackageName,
    #[error("mod package output must use a .ron extension")]
    PackageExtension,
    #[error("mod execution is disabled after an earlier failure")]
    Disabled,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ModPackage {
    format: String,
    version: u32,
    name: String,
    module: Vec<u8>,
}

impl ModPackage {
    fn validate(&self) -> Result<(), ModError> {
        if self.format != PACKAGE_FORMAT || self.version != PACKAGE_VERSION {
            return Err(ModError::PackageVersion);
        }
        if self.name.trim().is_empty() || self.name.len() > 120 {
            return Err(ModError::PackageName);
        }
        if self.module.len() > MODULE_BYTES {
            return Err(ModError::TooLarge("module"));
        }
        Ok(())
    }
}

/// Commands accepted by the game. Apply these only after a successful tick.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ModActions {
    pub ai_aggression: Option<f32>,
}

struct ModState {
    limits: StoreLimits,
    tick: u32,
    actions: ModActions,
}

pub struct ModHost {
    engine: Engine,
    linker: Linker<ModState>,
}

impl ModHost {
    pub fn new() -> Result<Self, ModError> {
        let mut config = Config::new();
        config.consume_fuel(true);
        config.wasm_multi_memory(false);
        config.wasm_memory64(false);
        config.wasm_relaxed_simd(false);
        config.cranelift_nan_canonicalization(true);

        let engine = Engine::new(&config)?;
        let mut linker = Linker::<ModState>::new(&engine);
        linker.func_wrap(ABI, "tick_index", |caller: Caller<'_, ModState>| {
            caller.data().tick as i32
        })?;
        linker.func_wrap(
            ABI,
            "set_ai_aggression",
            |mut caller: Caller<'_, ModState>, permille: i32| {
                caller.data_mut().actions.ai_aggression =
                    Some(permille.clamp(0, 1000) as f32 / 1000.0);
            },
        )?;
        Ok(Self { engine, linker })
    }

    /// Load a freestanding Wasm/WAT module or a self-contained RON mod package.
    pub fn load(&self, path: impl AsRef<Path>) -> Result<ModInstance, ModError> {
        let path = path.as_ref();
        if is_package_path(path) {
            let package = read_bounded(path, PACKAGE_BYTES, "package")?;
            let package: ModPackage = ron::de::from_bytes(&package)?;
            package.validate()?;
            return self.load_module(&package.module);
        }
        let module = read_bounded(path, MODULE_BYTES, "module")?;
        self.load_module(&module)
    }

    /// Validate a freestanding module and package its portable Wasm or WAT source.
    pub fn package(
        &self,
        module_path: impl AsRef<Path>,
        output_path: impl AsRef<Path>,
        name: &str,
    ) -> Result<(), ModError> {
        let output_path = output_path.as_ref();
        if !is_package_path(output_path) {
            return Err(ModError::PackageExtension);
        }
        let package = ModPackage {
            format: PACKAGE_FORMAT.into(),
            version: PACKAGE_VERSION,
            name: name.trim().into(),
            module: read_bounded(module_path.as_ref(), MODULE_BYTES, "module")?,
        };
        package.validate()?;
        self.load_module(&package.module)?;
        let contents = ron::to_string(&package)?;
        if contents.len() > PACKAGE_BYTES {
            return Err(ModError::TooLarge("package"));
        }
        let directory = output_path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        let mut draft = tempfile::NamedTempFile::new_in(directory)?;
        draft.write_all(contents.as_bytes())?;
        draft.persist(output_path).map_err(|error| error.error)?;
        Ok(())
    }

    /// Load a module and run one tick for previewing errors in the editor.
    pub fn run_tick(&self, path: impl AsRef<Path>) -> Result<(), ModError> {
        self.load(path)?.tick(0)?;
        Ok(())
    }

    fn load_module(&self, bytes: &[u8]) -> Result<ModInstance, ModError> {
        let module = Module::new(&self.engine, bytes)?;
        let limits = StoreLimitsBuilder::new()
            .memory_size(WASM_MEMORY_BYTES)
            .table_elements(4096)
            .instances(1)
            .tables(4)
            .memories(1)
            .trap_on_grow_failure(true)
            .build();
        let mut store = Store::new(
            &self.engine,
            ModState {
                limits,
                tick: 0,
                actions: ModActions::default(),
            },
        );
        store.limiter(|state| &mut state.limits);
        store.set_fuel(FUEL_PER_CALL)?;
        let instance = self.linker.instantiate(&mut store, &module)?;
        let tick = instance
            .get_export(&mut store, "mod_tick")
            .map(|_| instance.get_typed_func::<(), ()>(&mut store, "mod_tick"))
            .transpose()?;
        Ok(ModInstance {
            store,
            tick,
            failed: false,
        })
    }
}

pub struct ModInstance {
    store: Store<ModState>,
    tick: Option<TypedFunc<(), ()>>,
    failed: bool,
}

impl ModInstance {
    /// Run the mod at a simulation tick, preserving its Wasm memory between calls.
    pub fn tick(&mut self, tick: u32) -> Result<ModActions, ModError> {
        if self.failed {
            return Err(ModError::Disabled);
        }
        self.store.set_fuel(FUEL_PER_CALL)?;
        let state = self.store.data_mut();
        state.tick = tick;
        state.actions = ModActions::default();
        if let Some(function) = &self.tick
            && let Err(error) = function.call(&mut self.store, ())
        {
            self.failed = true;
            return Err(error.into());
        }
        Ok(self.store.data().actions)
    }
}

fn is_package_path(path: &Path) -> bool {
    path.extension().is_some_and(|extension| extension == "ron")
}

fn read_bounded(path: &Path, limit: usize, label: &'static str) -> Result<Vec<u8>, ModError> {
    let mut bytes = Vec::new();
    File::open(path)?
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > limit {
        return Err(ModError::TooLarge(label));
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use wasmtime::Trap;

    const PATROL: &[u8] = include_bytes!("../../../examples/patrol.wat");

    #[test]
    fn gameplay_api_reads_simulation_ticks_and_returns_actions() {
        let host = ModHost::new().expect("create host");
        let mut module = host.load_module(PATROL).expect("load sample mod");
        assert_eq!(module.tick(0).unwrap().ai_aggression, Some(0.35));
        assert_eq!(module.tick(180).unwrap().ai_aggression, Some(0.85));
        assert_eq!(module.tick(360).unwrap().ai_aggression, Some(0.35));
    }

    #[test]
    fn store_preserves_globals_and_tick_actions_are_cleared() {
        let host = ModHost::new().expect("create host");
        let mut module = host
            .load_module(
                br#"(module
                    (import "fps_v1" "set_ai_aggression" (func $set (param i32)))
                    (global $called (mut i32) (i32.const 0))
                    (func (export "mod_tick")
                        (if (i32.eqz (global.get $called))
                            (then
                                (call $set (i32.const 1001))
                                (global.set $called (i32.const 1))))))"#,
            )
            .expect("valid mod");

        assert_eq!(module.tick(1).unwrap().ai_aggression, Some(1.0));
        assert_eq!(module.tick(2).unwrap(), ModActions::default());
    }

    #[test]
    fn fuel_exhaustion_disables_the_module() {
        let host = ModHost::new().expect("create host");
        let mut module = host
            .load_module(br#"(module (func (export "mod_tick") (loop br 0)))"#)
            .expect("valid mod");
        let result = module.tick(0);
        assert!(
            matches!(result, Err(ModError::Wasm(error)) if error.downcast_ref::<Trap>() == Some(&Trap::OutOfFuel))
        );
        assert!(matches!(module.tick(1), Err(ModError::Disabled)));
    }

    #[test]
    fn wasi_file_and_network_imports_are_unavailable() {
        let host = ModHost::new().expect("create host");
        for name in ["path_open", "sock_accept"] {
            let source = format!(r#"(module (import "wasi_snapshot_preview1" "{name}" (func)))"#);
            assert!(matches!(
                host.load_module(source.as_bytes()),
                Err(ModError::Wasm(error)) if error.to_string().contains(name)
            ));
        }
    }

    #[test]
    fn memory_limit_rejects_oversized_memory() {
        let host = ModHost::new().expect("create host");
        assert!(matches!(
            host.load_module(b"(module (memory 257))"),
            Err(ModError::Wasm(_))
        ));
    }

    #[test]
    fn package_round_trip_works_without_the_original_file() {
        let directory = tempfile::tempdir().unwrap();
        let module = directory.path().join("patrol.wat");
        let package = directory.path().join("patrol.mod.ron");
        std::fs::write(&module, PATROL).unwrap();

        let host = ModHost::new().expect("create host");
        host.package(&module, &package, "Patrol")
            .expect("package mod");
        std::fs::remove_file(module).unwrap();
        let mut instance = host.load(&package).expect("load self-contained package");
        assert_eq!(instance.tick(180).unwrap().ai_aggression, Some(0.85));
    }
}
