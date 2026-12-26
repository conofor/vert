//! A thin binding to the ONNX Runtime C API: just enough to run a voice model.
//!
//! The library is opened with `dlopen` when the first voice is loaded and is
//! never linked into the application.
//!
//! Why not the `ort` crate: opening a Piper voice takes 7–10 seconds of CPU
//! unless memory reuse is switched off, and ONNX Runtime's C API has no switch
//! for it — the Python binding flips a field of the options object directly.
//! Going through the C API ourselves allows the same, guarded by a check of
//! the object's layout (see [`memory_reuse_offset`]).
//!
//! Everything here belongs to API version 17, so any runtime from 1.17 on works.

use std::ffi::{CStr, CString};
use std::path::{Path, PathBuf};
use std::ptr::{self, NonNull};
use std::sync::OnceLock;

use libloading::Library;
use ort_sys::{
    GraphOptimizationLevel, ONNXTensorElementDataType as ElementType, ORT_API_VERSION,
    OrtAllocator, OrtAllocatorType, OrtApi, OrtApiBase, OrtEnv, OrtLoggingLevel, OrtMemType,
    OrtMemoryInfo, OrtSession, OrtSessionOptions, OrtStatusPtr, OrtTensorTypeAndShapeInfo,
    OrtValue,
};

const FLOAT: ElementType = ElementType::ONNX_TENSOR_ELEMENT_DATA_TYPE_FLOAT;
const INT64: ElementType = ElementType::ONNX_TENSOR_ELEMENT_DATA_TYPE_INT64;

/// A raw pointer that may be shared between threads: ONNX Runtime's environment
/// and sessions are thread-safe.
struct Raw<T>(NonNull<T>);

unsafe impl<T> Send for Raw<T> {}
unsafe impl<T> Sync for Raw<T> {}

/// The loaded library together with an environment.
pub struct Runtime {
    _library: Library,
    api: &'static OrtApi,
    version: &'static str,
    env: Raw<OrtEnv>,
    memory_info: Raw<OrtMemoryInfo>,
}

/// Settings of a voice session; see [`crate::tts`] for the reasoning behind them.
#[derive(Debug, Clone, Copy)]
pub struct SessionSettings {
    /// Worker threads; two balances latency against CPU use.
    pub threads: i32,
}

impl Default for SessionSettings {
    fn default() -> Self {
        Self { threads: 2 }
    }
}

/// An open model.
pub struct Session {
    runtime: &'static Runtime,
    ptr: Raw<OrtSession>,
    input_names: Vec<String>,
    output_name: String,
}

/// A tensor handed to [`Session::run`], borrowing its data.
pub enum Tensor<'a> {
    /// 64-bit integers.
    Int64 {
        /// Shape, in the order ONNX Runtime expects.
        shape: Vec<i64>,
        /// Elements.
        data: &'a [i64],
    },
    /// 32-bit floats.
    Float {
        /// Shape, in the order ONNX Runtime expects.
        shape: Vec<i64>,
        /// Elements.
        data: &'a [f32],
    },
}

impl Tensor<'_> {
    fn element_type(&self) -> ElementType {
        match self {
            Tensor::Int64 { .. } => INT64,
            Tensor::Float { .. } => FLOAT,
        }
    }

    fn shape(&self) -> &[i64] {
        match self {
            Tensor::Int64 { shape, .. } | Tensor::Float { shape, .. } => shape,
        }
    }

    fn bytes(&self) -> &[u8] {
        fn as_bytes<T>(data: &[T]) -> &[u8] {
            // SAFETY: reading the representation of a slice of plain numbers as bytes.
            unsafe { std::slice::from_raw_parts(data.as_ptr().cast(), std::mem::size_of_val(data)) }
        }
        match self {
            Tensor::Int64 { data, .. } => as_bytes(data),
            Tensor::Float { data, .. } => as_bytes(data),
        }
    }
}

/// Turns a status into `Err` with ONNX Runtime's message.
fn check(api: &OrtApi, status: OrtStatusPtr) -> Result<(), String> {
    if status.0.is_null() {
        return Ok(());
    }
    // SAFETY: the status is valid until released; the message belongs to it.
    unsafe {
        let message = CStr::from_ptr((api.GetErrorMessage)(status.0))
            .to_string_lossy()
            .into_owned();
        (api.ReleaseStatus)(status.0);
        Err(message)
    }
}

/// File name of the shared library on this platform.
pub fn library_file_name() -> String {
    format!(
        "{}onnxruntime{}",
        std::env::consts::DLL_PREFIX,
        std::env::consts::DLL_SUFFIX
    )
}

impl Runtime {
    /// Opens the library at `path` and creates an environment.
    pub fn load(path: &Path) -> Result<Self, String> {
        let library = unsafe { Library::new(path) }
            .map_err(|error| format!("{}: {error}", path.display()))?;
        // SAFETY: `OrtGetApiBase` is the documented entry point of the library. The API
        // table and the version string belong to the library, which is never unloaded.
        let (api, version): (&'static OrtApi, *const std::ffi::c_char) = unsafe {
            let get_api_base: libloading::Symbol<unsafe extern "C" fn() -> *const OrtApiBase> =
                library
                    .get(b"OrtGetApiBase\0")
                    .map_err(|error| format!("{}: {error}", path.display()))?;
            let base = get_api_base();
            if base.is_null() {
                return Err("OrtGetApiBase returned null".into());
            }
            let api = ((*base).GetApi)(ORT_API_VERSION);
            if api.is_null() {
                return Err(format!(
                    "the library does not support API version {ORT_API_VERSION}"
                ));
            }
            (&*api, ((*base).GetVersionString)())
        };
        let version = unsafe { CStr::from_ptr(version) }.to_str().unwrap_or("");

        let mut env: *mut OrtEnv = ptr::null_mut();
        check(api, unsafe {
            (api.CreateEnv)(
                OrtLoggingLevel::ORT_LOGGING_LEVEL_WARNING,
                c"vert".as_ptr(),
                &mut env,
            )
        })?;
        let mut memory_info: *mut OrtMemoryInfo = ptr::null_mut();
        check(api, unsafe {
            (api.CreateCpuMemoryInfo)(
                OrtAllocatorType::OrtDeviceAllocator,
                OrtMemType::OrtMemTypeDefault,
                &mut memory_info,
            )
        })?;
        Ok(Self {
            _library: library,
            api,
            version,
            env: Raw(NonNull::new(env).ok_or("no environment")?),
            memory_info: Raw(NonNull::new(memory_info).ok_or("no memory info")?),
        })
    }

    /// The library's version string.
    pub fn version(&self) -> &'static str {
        self.version
    }

    /// Opens the model at `path` with the given settings. Errors describe what
    /// went wrong inside ONNX Runtime; naming the file is up to the caller.
    pub fn open_session(
        &'static self,
        path: &Path,
        settings: &SessionSettings,
    ) -> Result<Session, String> {
        let api = self.api;
        let mut options: *mut OrtSessionOptions = ptr::null_mut();
        check(api, unsafe { (api.CreateSessionOptions)(&mut options) })?;
        let configured = (|| {
            check(api, unsafe {
                (api.SetIntraOpNumThreads)(options, settings.threads)
            })?;
            // Optimising the graph costs more at load time than it saves on short utterances.
            check(api, unsafe {
                (api.SetSessionGraphOptimizationLevel)(
                    options,
                    GraphOptimizationLevel::ORT_DISABLE_ALL,
                )
            })?;
            check(api, unsafe { (api.DisableMemPattern)(options) })?;
            // The workers sleep between runs instead of spinning on the CPU.
            check(api, unsafe {
                (api.AddSessionConfigEntry)(
                    options,
                    c"session.intra_op.allow_spinning".as_ptr(),
                    c"0".as_ptr(),
                )
            })?;
            disable_memory_reuse(api, options);
            Ok(())
        })();
        if let Err(error) = configured {
            unsafe { (api.ReleaseSessionOptions)(options) };
            return Err(error);
        }

        #[cfg(unix)]
        let model = CString::new(path.to_string_lossy().as_bytes())
            .map_err(|_| "the model path is not valid".to_string())?;
        #[cfg(windows)]
        let model: Vec<u16> = std::os::windows::ffi::OsStrExt::encode_wide(path.as_os_str())
            .chain(Some(0))
            .collect();
        let mut session: *mut OrtSession = ptr::null_mut();
        let opened = check(api, unsafe {
            (api.CreateSession)(self.env.0.as_ptr(), model.as_ptr(), options, &mut session)
        });
        unsafe { (api.ReleaseSessionOptions)(options) };
        opened?;
        let session = NonNull::new(session).ok_or_else(|| "no session".to_string())?;

        // Input names tell whether the model takes a speaker id; the first
        // output is the waveform.
        let mut names = Names {
            inputs: Vec::new(),
            output: String::from("output"),
        };
        if let Err(error) = list_names(api, session.as_ptr(), &mut names) {
            unsafe { (api.ReleaseSession)(session.as_ptr()) };
            return Err(error);
        }
        Ok(Session {
            runtime: self,
            ptr: Raw(session),
            input_names: names.inputs,
            output_name: names.output,
        })
    }
}

struct Names {
    inputs: Vec<String>,
    output: String,
}

fn list_names(api: &OrtApi, session: *const OrtSession, names: &mut Names) -> Result<(), String> {
    let mut allocator: *mut OrtAllocator = ptr::null_mut();
    check(api, unsafe {
        (api.GetAllocatorWithDefaultOptions)(&mut allocator)
    })?;
    let name_of = |get: unsafe extern "system" fn(
        *const OrtSession,
        usize,
        *mut OrtAllocator,
        *mut *mut std::ffi::c_char,
    ) -> OrtStatusPtr,
                   index: usize|
     -> Result<String, String> {
        let mut name: *mut std::ffi::c_char = ptr::null_mut();
        check(api, unsafe { get(session, index, allocator, &mut name) })?;
        // SAFETY: the name is a valid string until it is freed below.
        let text = unsafe { CStr::from_ptr(name) }
            .to_string_lossy()
            .into_owned();
        check(api, unsafe { (api.AllocatorFree)(allocator, name.cast()) })?;
        Ok(text)
    };
    let mut count = 0;
    check(api, unsafe {
        (api.SessionGetInputCount)(session, &mut count)
    })?;
    for index in 0..count {
        names.inputs.push(name_of(api.SessionGetInputName, index)?);
    }
    check(api, unsafe {
        (api.SessionGetOutputCount)(session, &mut count)
    })?;
    if count > 0 {
        names.output = name_of(api.SessionGetOutputName, 0)?;
    }
    Ok(())
}

/// What was done about memory reuse; see [`disable_memory_reuse`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MemoryReusePatch {
    /// The flag at this byte offset was cleared.
    Applied(usize),
    /// The options object does not have the expected layout; nothing was touched.
    Unrecognised,
    /// Not attempted because `VERT_ORT_NO_REUSE_PATCH` is set.
    Skipped,
}

static MEMORY_REUSE_PATCH: OnceLock<MemoryReusePatch> = OnceLock::new();

/// Switches memory reuse off by clearing its flag in the options object.
///
/// The flag is `bool enable_mem_reuse`, declared right after `bool
/// enable_mem_pattern` in ONNX Runtime's `SessionOptions`. Its offset is found
/// by comparing option objects that differ only in `enable_mem_pattern`, and
/// the write happens only if the surrounding bytes look exactly like the three
/// default-on flags. With any other layout nothing is touched and the session
/// simply takes longer to open.
fn disable_memory_reuse(api: &OrtApi, options: *mut OrtSessionOptions) {
    let patch = if std::env::var_os("VERT_ORT_NO_REUSE_PATCH").is_some() {
        MemoryReusePatch::Skipped
    } else {
        match memory_reuse_offset(api) {
            Some(offset) => {
                // SAFETY: the live object is as long as the snapshots the offset was found in.
                unsafe { *(options as *mut u8).add(offset) = 0 };
                MemoryReusePatch::Applied(offset)
            }
            None => MemoryReusePatch::Unrecognised,
        }
    };
    let _ = MEMORY_REUSE_PATCH.set(patch);
}

/// What the last call of [`disable_memory_reuse`] did, for diagnostics; `None`
/// before any session was opened.
pub fn memory_reuse_patch() -> Option<MemoryReusePatch> {
    MEMORY_REUSE_PATCH.get().copied()
}

/// Byte offset of `enable_mem_reuse`, or `None` if the layout is not the
/// expected one.
fn memory_reuse_offset(api: &OrtApi) -> Option<usize> {
    const BYTES: usize = 128;
    // Pointers to strings and maps inside the object differ between any two
    // objects, so take several samples of each kind and keep only the bytes
    // that are stable within a kind but differ between the two kinds.
    let snapshot = |memory_pattern: bool| -> Option<Vec<u8>> {
        let mut options: *mut OrtSessionOptions = ptr::null_mut();
        check(api, unsafe { (api.CreateSessionOptions)(&mut options) }).ok()?;
        if !memory_pattern {
            check(api, unsafe { (api.DisableMemPattern)(options) }).ok()?;
        }
        // SAFETY: the object is at least `BYTES` bytes long (it holds several
        // strings and maps after the flags).
        let bytes = unsafe { std::slice::from_raw_parts(options as *const u8, BYTES) }.to_vec();
        unsafe { (api.ReleaseSessionOptions)(options) };
        Some(bytes)
    };
    let samples = |memory_pattern: bool| {
        (0..8)
            .filter_map(|_| snapshot(memory_pattern))
            .collect::<Vec<_>>()
    };
    let (plain, without_pattern) = (samples(true), samples(false));
    if plain.len() < 4 || without_pattern.len() < 4 {
        return None;
    }
    let stable = |objects: &[Vec<u8>], offset: usize| {
        objects
            .windows(2)
            .all(|pair| pair[0][offset] == pair[1][offset])
    };
    let mut candidates = (0..BYTES.saturating_sub(3)).filter(|&offset| {
        stable(&plain, offset)
            && stable(&without_pattern, offset)
            && plain[0][offset] != without_pattern[0][offset]
    });
    let offset = candidates.next()?;
    if candidates.next().is_some() {
        return None;
    }
    //   bool enable_mem_pattern = true; bool enable_mem_reuse = true; bool enable_cpu_mem_arena = true;
    let (plain, without_pattern) = (&plain[0], &without_pattern[0]);
    let looks_right =
        plain[offset..offset + 3] == [1, 1, 1] && without_pattern[offset..offset + 3] == [0, 1, 1];
    looks_right.then_some(offset + 1)
}

impl Session {
    /// Names of the model's inputs, in order.
    pub fn input_names(&self) -> &[String] {
        &self.input_names
    }

    /// Runs the model and returns its first output, copied as 32-bit floats.
    pub fn run(&self, inputs: &[(&str, Tensor<'_>)]) -> Result<Vec<f32>, String> {
        let api = self.runtime.api;
        let mut names: Vec<CString> = Vec::with_capacity(inputs.len());
        let mut values: Vec<*mut OrtValue> = Vec::with_capacity(inputs.len());
        let created = (|| {
            for (name, tensor) in inputs {
                let element_size = match tensor {
                    Tensor::Int64 { .. } => 8,
                    Tensor::Float { .. } => 4,
                };
                let elements = tensor.shape().iter().product::<i64>().max(0) as usize;
                if tensor.bytes().len() != elements * element_size {
                    return Err(format!("input `{name}`: the shape does not match the data"));
                }
                let mut value: *mut OrtValue = ptr::null_mut();
                check(api, unsafe {
                    (api.CreateTensorWithDataAsOrtValue)(
                        self.runtime.memory_info.0.as_ptr(),
                        tensor.bytes().as_ptr() as *mut std::ffi::c_void,
                        tensor.bytes().len(),
                        tensor.shape().as_ptr(),
                        tensor.shape().len(),
                        tensor.element_type(),
                        &mut value,
                    )
                })
                .map_err(|error| format!("input `{name}`: {error}"))?;
                names.push(CString::new(*name).map_err(|_| "input name is not valid".to_string())?);
                values.push(value);
            }
            Ok(())
        })();

        let finished = created.and_then(|()| {
            let name_pointers: Vec<*const std::ffi::c_char> =
                names.iter().map(|name| name.as_ptr()).collect();
            let output_name = CString::new(self.output_name.as_str())
                .map_err(|_| "output name is not valid".to_string())?;
            let output_names = [output_name.as_ptr()];
            let mut output: *mut OrtValue = ptr::null_mut();
            let status = unsafe {
                (api.Run)(
                    self.ptr.0.as_ptr(),
                    ptr::null(),
                    name_pointers.as_ptr(),
                    values.as_ptr().cast(),
                    values.len(),
                    output_names.as_ptr(),
                    output_names.len(),
                    &mut output,
                )
            };
            let samples = if output.is_null() {
                Err("the model returned no output".into())
            } else {
                read_floats(api, output)
            };
            if !output.is_null() {
                unsafe { (api.ReleaseValue)(output) };
            }
            check(api, status)?;
            samples
        });
        for value in values {
            unsafe { (api.ReleaseValue)(value) };
        }
        finished
    }
}

/// Copies the elements of a float tensor.
fn read_floats(api: &OrtApi, value: *const OrtValue) -> Result<Vec<f32>, String> {
    let mut info: *mut OrtTensorTypeAndShapeInfo = ptr::null_mut();
    check(api, unsafe {
        (api.GetTensorTypeAndShape)(value, &mut info)
    })?;
    let mut element_type: ElementType = FLOAT;
    let mut count = 0;
    let read = check(api, unsafe {
        (api.GetTensorElementType)(info, &mut element_type)
    })
    .and_then(|()| {
        check(api, unsafe {
            (api.GetTensorShapeElementCount)(info, &mut count)
        })
    })
    .and_then(|()| {
        if element_type == FLOAT {
            Ok(())
        } else {
            Err(format!(
                "the model output is not 32-bit float (type {element_type:?})"
            ))
        }
    });
    unsafe { (api.ReleaseTensorTypeAndShapeInfo)(info) };
    read?;
    let mut data: *mut std::ffi::c_void = ptr::null_mut();
    check(api, unsafe {
        (api.GetTensorMutableData)(value.cast_mut(), &mut data)
    })?;
    // SAFETY: ONNX Runtime returns a pointer to `count` floats, valid while the value lives.
    Ok(unsafe { std::slice::from_raw_parts(data as *const f32, count) }.to_vec())
}

impl Drop for Session {
    fn drop(&mut self) {
        unsafe { (self.runtime.api.ReleaseSession)(self.ptr.0.as_ptr()) };
    }
}

/// Where the shared library may live, in search order.
pub fn library_candidates() -> Vec<PathBuf> {
    let file = library_file_name();
    let mut paths = Vec::new();
    if let Some(path) = std::env::var_os("VERT_ORT_LIB") {
        paths.push(PathBuf::from(path));
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        paths.push(dir.join(&file));
    }
    if let Some(data) = std::env::var_os("VERT_DATA_DIR") {
        paths.push(
            PathBuf::from(data)
                .join("packs/shared/onnxruntime")
                .join(&file),
        );
    }
    if let Some(root) = std::env::var_os("VERT_ROOT") {
        // The development sysroot inside the project.
        paths.push(
            PathBuf::from(root)
                .join(".sysroot/usr/lib/onnxruntime")
                .join(&file),
        );
    }
    paths
}

static RUNTIME: OnceLock<Result<Runtime, String>> = OnceLock::new();

/// Like [`runtime`], but loading the library from `path`; the first call
/// decides for the process.
pub fn runtime_at(path: &Path) -> Result<&'static Runtime, String> {
    let current = || {
        RUNTIME
            .get()
            .expect("set just above")
            .as_ref()
            .map_err(|message| message.clone())
    };
    if RUNTIME.get().is_none() {
        let _ = RUNTIME.set(Runtime::load(path));
    }
    current()
}

/// The process-wide runtime, loaded on first use: `VERT_ORT_LIB` wins, then
/// the other candidates in order, then the system loader's search path.
pub fn runtime() -> Result<&'static Runtime, String> {
    RUNTIME
        .get_or_init(|| {
            let path = std::env::var_os("VERT_ORT_LIB")
                .map(PathBuf::from)
                .or_else(|| library_candidates().into_iter().find(|path| path.is_file()))
                .unwrap_or_else(|| PathBuf::from(library_file_name()));
            Runtime::load(&path).map_err(|error| format!("{error}; set VERT_ORT_LIB to the library if it is not in the system search path"))
        })
        .as_ref()
        .map_err(|message| message.clone())
}
