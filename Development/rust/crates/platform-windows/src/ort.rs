//! Narrow, dynamically loaded ONNX Runtime C API wrapper for local CPU ML
//! models (e.g. YAMNet audio event classification). Uses `LoadLibraryExW` with
//! explicit absolute paths and no external Rust crate dependencies.

use std::{
    ffi::{CStr, CString, c_char, c_int, c_void},
    io,
    os::windows::ffi::OsStrExt,
    path::Path,
    ptr,
};
use windows_sys::Win32::{
    Foundation::FreeLibrary,
    System::LibraryLoader::{
        GetProcAddress, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32,
        LoadLibraryExW,
    },
};

const ORT_API_VERSION_MIN: u32 = 17;
const ORT_LOGGING_LEVEL_ERROR: c_int = 3;
const ORT_ENABLE_ALL: c_int = 99;
const ORT_ARENA_ALLOCATOR: c_int = 1;
const ORT_MEM_TYPE_DEFAULT: c_int = 0;
const ONNX_TENSOR_ELEMENT_DATA_TYPE_FLOAT: c_int = 1;

// Exact 0-based slot indices from `struct OrtApi` in `onnxruntime_c_api.h` (stable since API v1).
const SLOT_GET_ERROR_MESSAGE: usize = 2;
const SLOT_CREATE_ENV: usize = 3;
const SLOT_CREATE_SESSION: usize = 7;
const SLOT_RUN: usize = 9;
const SLOT_CREATE_SESSION_OPTIONS: usize = 10;
const SLOT_SET_GRAPH_OPT_LEVEL: usize = 23;
const SLOT_SET_INTRA_OP_THREADS: usize = 24;
const SLOT_SESSION_GET_INPUT_COUNT: usize = 30;
const SLOT_SESSION_GET_OUTPUT_COUNT: usize = 31;
const SLOT_SESSION_GET_INPUT_NAME: usize = 36;
const SLOT_SESSION_GET_OUTPUT_NAME: usize = 37;
const SLOT_CREATE_TENSOR_WITH_DATA: usize = 49;
const SLOT_GET_TENSOR_MUTABLE_DATA: usize = 51;
const SLOT_GET_DIMENSIONS_COUNT: usize = 61;
const SLOT_GET_DIMENSIONS: usize = 62;
const SLOT_GET_TENSOR_TYPE_AND_SHAPE: usize = 65;
const SLOT_CREATE_CPU_MEMORY_INFO: usize = 69;
const SLOT_ALLOCATOR_FREE: usize = 76;
const SLOT_GET_ALLOCATOR_DEFAULT: usize = 78;
const SLOT_RELEASE_ENV: usize = 92;
const SLOT_RELEASE_STATUS: usize = 93;
const SLOT_RELEASE_MEMORY_INFO: usize = 94;
const SLOT_RELEASE_SESSION: usize = 95;
const SLOT_RELEASE_VALUE: usize = 96;
const SLOT_RELEASE_TENSOR_TYPE_AND_SHAPE: usize = 99;
const SLOT_RELEASE_SESSION_OPTIONS: usize = 100;

#[repr(C)]
struct OrtApiBase {
    get_api: unsafe extern "system" fn(u32) -> *const *const c_void,
    get_version_string: unsafe extern "system" fn() -> *const c_char,
}

type OrtGetApiBaseFn = unsafe extern "system" fn() -> *const OrtApiBase;
type GetErrorMessageFn = unsafe extern "system" fn(*const c_void) -> *const c_char;
type CreateEnvFn = unsafe extern "system" fn(c_int, *const c_char, *mut *mut c_void) -> *mut c_void;
type CreateSessionOptionsFn = unsafe extern "system" fn(*mut *mut c_void) -> *mut c_void;
type SetGraphOptLevelFn = unsafe extern "system" fn(*mut c_void, c_int) -> *mut c_void;
type SetIntraOpThreadsFn = unsafe extern "system" fn(*mut c_void, c_int) -> *mut c_void;
type CreateSessionFn = unsafe extern "system" fn(
    *const c_void,
    *const u16,
    *const c_void,
    *mut *mut c_void,
) -> *mut c_void;
type SessionGetCountFn = unsafe extern "system" fn(*const c_void, *mut usize) -> *mut c_void;
type SessionGetNameFn =
    unsafe extern "system" fn(*const c_void, usize, *mut c_void, *mut *mut c_char) -> *mut c_void;
type GetAllocatorDefaultFn = unsafe extern "system" fn(*mut *mut c_void) -> *mut c_void;
type AllocatorFreeFn = unsafe extern "system" fn(*mut c_void, *mut c_void) -> *mut c_void;
type CreateCpuMemoryInfoFn =
    unsafe extern "system" fn(c_int, c_int, *mut *mut c_void) -> *mut c_void;
type CreateTensorWithDataFn = unsafe extern "system" fn(
    *const c_void,
    *mut c_void,
    usize,
    *const i64,
    usize,
    c_int,
    *mut *mut c_void,
) -> *mut c_void;
type RunFn = unsafe extern "system" fn(
    *mut c_void,
    *const c_void,
    *const *const c_char,
    *const *const c_void,
    usize,
    *const *const c_char,
    usize,
    *mut *mut c_void,
) -> *mut c_void;
type GetTensorTypeAndShapeFn =
    unsafe extern "system" fn(*const c_void, *mut *mut c_void) -> *mut c_void;
type GetDimensionsCountFn = unsafe extern "system" fn(*const c_void, *mut usize) -> *mut c_void;
type GetDimensionsFn = unsafe extern "system" fn(*const c_void, *mut i64, usize) -> *mut c_void;
type GetTensorMutableDataFn =
    unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> *mut c_void;
type ReleaseFn = unsafe extern "system" fn(*mut c_void);

#[derive(Clone, Copy)]
struct OrtFns {
    get_error_message: GetErrorMessageFn,
    create_env: CreateEnvFn,
    create_session_options: CreateSessionOptionsFn,
    set_graph_opt_level: SetGraphOptLevelFn,
    set_intra_op_threads: SetIntraOpThreadsFn,
    create_session: CreateSessionFn,
    session_get_input_count: SessionGetCountFn,
    session_get_output_count: SessionGetCountFn,
    session_get_input_name: SessionGetNameFn,
    session_get_output_name: SessionGetNameFn,
    get_allocator_default: GetAllocatorDefaultFn,
    allocator_free: AllocatorFreeFn,
    create_cpu_memory_info: CreateCpuMemoryInfoFn,
    create_tensor_with_data: CreateTensorWithDataFn,
    run: RunFn,
    get_tensor_type_and_shape: GetTensorTypeAndShapeFn,
    get_dimensions_count: GetDimensionsCountFn,
    get_dimensions: GetDimensionsFn,
    get_tensor_mutable_data: GetTensorMutableDataFn,
    release_env: ReleaseFn,
    release_status: ReleaseFn,
    release_memory_info: ReleaseFn,
    release_session: ReleaseFn,
    release_value: ReleaseFn,
    release_tensor_type_and_shape: ReleaseFn,
    release_session_options: ReleaseFn,
}

impl OrtFns {
    unsafe fn from_table(table: *const *const c_void) -> io::Result<Self> {
        unsafe fn slot<T: Copy>(table: *const *const c_void, idx: usize) -> io::Result<T> {
            let ptr = unsafe { *table.add(idx) };
            if ptr.is_null() {
                return Err(io::Error::other(format!(
                    "ONNX Runtime API table slot {idx} is null"
                )));
            }
            // SAFETY: `table` points to the verified `OrtApi` vtable whose
            // slots are C function pointers matching our exact header audit.
            Ok(unsafe { std::mem::transmute_copy::<*const c_void, T>(&ptr) })
        }
        unsafe {
            Ok(Self {
                get_error_message: slot(table, SLOT_GET_ERROR_MESSAGE)?,
                create_env: slot(table, SLOT_CREATE_ENV)?,
                create_session_options: slot(table, SLOT_CREATE_SESSION_OPTIONS)?,
                set_graph_opt_level: slot(table, SLOT_SET_GRAPH_OPT_LEVEL)?,
                set_intra_op_threads: slot(table, SLOT_SET_INTRA_OP_THREADS)?,
                create_session: slot(table, SLOT_CREATE_SESSION)?,
                session_get_input_count: slot(table, SLOT_SESSION_GET_INPUT_COUNT)?,
                session_get_output_count: slot(table, SLOT_SESSION_GET_OUTPUT_COUNT)?,
                session_get_input_name: slot(table, SLOT_SESSION_GET_INPUT_NAME)?,
                session_get_output_name: slot(table, SLOT_SESSION_GET_OUTPUT_NAME)?,
                get_allocator_default: slot(table, SLOT_GET_ALLOCATOR_DEFAULT)?,
                allocator_free: slot(table, SLOT_ALLOCATOR_FREE)?,
                create_cpu_memory_info: slot(table, SLOT_CREATE_CPU_MEMORY_INFO)?,
                create_tensor_with_data: slot(table, SLOT_CREATE_TENSOR_WITH_DATA)?,
                run: slot(table, SLOT_RUN)?,
                get_tensor_type_and_shape: slot(table, SLOT_GET_TENSOR_TYPE_AND_SHAPE)?,
                get_dimensions_count: slot(table, SLOT_GET_DIMENSIONS_COUNT)?,
                get_dimensions: slot(table, SLOT_GET_DIMENSIONS)?,
                get_tensor_mutable_data: slot(table, SLOT_GET_TENSOR_MUTABLE_DATA)?,
                release_env: slot(table, SLOT_RELEASE_ENV)?,
                release_status: slot(table, SLOT_RELEASE_STATUS)?,
                release_memory_info: slot(table, SLOT_RELEASE_MEMORY_INFO)?,
                release_session: slot(table, SLOT_RELEASE_SESSION)?,
                release_value: slot(table, SLOT_RELEASE_VALUE)?,
                release_tensor_type_and_shape: slot(table, SLOT_RELEASE_TENSOR_TYPE_AND_SHAPE)?,
                release_session_options: slot(table, SLOT_RELEASE_SESSION_OPTIONS)?,
            })
        }
    }

    unsafe fn check(&self, status: *mut c_void) -> io::Result<()> {
        if status.is_null() {
            return Ok(());
        }
        let msg = unsafe {
            let raw = (self.get_error_message)(status);
            let s = if raw.is_null() {
                "Unknown ONNX Runtime error".to_owned()
            } else {
                CStr::from_ptr(raw).to_string_lossy().into_owned()
            };
            (self.release_status)(status);
            s
        };
        Err(io::Error::other(format!("ONNX Runtime error: {msg}")))
    }
}

/// Output tensor returned from an ONNX Runtime inference pass.
#[derive(Clone, Debug)]
pub struct OrtFloatTensor {
    pub shape: Vec<usize>,
    pub data: Vec<f32>,
}

/// Owned ONNX Runtime session loaded from an explicit `onnxruntime.dll` and
/// `.onnx` model path.
pub struct OrtSession {
    module: isize,
    fns: OrtFns,
    env: *mut c_void,
    session: *mut c_void,
    memory_info: *mut c_void,
    input_names: Vec<CString>,
    output_names: Vec<CString>,
}

// SAFETY: `OrtSession` owns independent ORT handles and `OrtSession::Run` is
// documented by Microsoft ONNX Runtime as safe to move between threads (we
// require `&mut self` for `run_f32` so access is serialized).
unsafe impl Send for OrtSession {}

impl OrtSession {
    /// Load `dll_path` (`onnxruntime.dll`) and initialize a CPU inference
    /// session for `model_path` with `intra_op_threads` worker threads.
    pub fn load(dll_path: &Path, model_path: &Path, intra_op_threads: usize) -> io::Result<Self> {
        if !dll_path.is_absolute() || !model_path.is_absolute() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "ONNX Runtime DLL and model paths must be absolute",
            ));
        }
        let dll_wide: Vec<u16> = dll_path.as_os_str().encode_wide().chain(Some(0)).collect();
        let model_wide: Vec<u16> = model_path
            .as_os_str()
            .encode_wide()
            .chain(Some(0))
            .collect();

        // SAFETY: `dll_wide` is NUL-terminated and absolute; `LOAD_LIBRARY_SEARCH_*`
        // prevents untrusted CWD DLL hijacking.
        let module = unsafe {
            LoadLibraryExW(
                dll_wide.as_ptr(),
                0,
                LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32,
            )
        };
        if module == 0 {
            return Err(io::Error::last_os_error());
        }

        let init = (|| -> io::Result<Self> {
            let sym = unsafe { GetProcAddress(module, c"OrtGetApiBase".as_ptr().cast()) };
            let Some(sym) = sym else {
                return Err(io::Error::other(
                    "onnxruntime.dll does not export OrtGetApiBase",
                ));
            };
            let get_base: OrtGetApiBaseFn = unsafe { std::mem::transmute(sym) };
            let base = unsafe { get_base() };
            if base.is_null() {
                return Err(io::Error::other("OrtGetApiBase returned null"));
            }
            let api_table = unsafe { ((*base).get_api)(ORT_API_VERSION_MIN) };
            if api_table.is_null() {
                return Err(io::Error::other(
                    "ONNX Runtime DLL does not support API version 17+",
                ));
            }
            let fns = unsafe { OrtFns::from_table(api_table)? };

            let mut env: *mut c_void = ptr::null_mut();
            let log_id = CString::new("sve-highlight").unwrap();
            unsafe {
                fns.check((fns.create_env)(
                    ORT_LOGGING_LEVEL_ERROR,
                    log_id.as_ptr(),
                    &mut env,
                ))?;
            }

            let mut opts: *mut c_void = ptr::null_mut();
            if let Err(err) = unsafe { fns.check((fns.create_session_options)(&mut opts)) } {
                unsafe { (fns.release_env)(env) };
                return Err(err);
            }
            let threads = intra_op_threads.clamp(1, 8) as c_int;
            let _ = unsafe { fns.check((fns.set_intra_op_threads)(opts, threads)) };
            let _ = unsafe { fns.check((fns.set_graph_opt_level)(opts, ORT_ENABLE_ALL)) };

            let mut session: *mut c_void = ptr::null_mut();
            let create_res = unsafe {
                fns.check((fns.create_session)(
                    env,
                    model_wide.as_ptr(),
                    opts,
                    &mut session,
                ))
            };
            unsafe { (fns.release_session_options)(opts) };
            if let Err(err) = create_res {
                unsafe { (fns.release_env)(env) };
                return Err(err);
            }

            let mut memory_info: *mut c_void = ptr::null_mut();
            if let Err(err) = unsafe {
                fns.check((fns.create_cpu_memory_info)(
                    ORT_ARENA_ALLOCATOR,
                    ORT_MEM_TYPE_DEFAULT,
                    &mut memory_info,
                ))
            } {
                unsafe {
                    (fns.release_session)(session);
                    (fns.release_env)(env);
                }
                return Err(err);
            }

            let (input_names, output_names) = match unsafe { read_io_names(&fns, session) } {
                Ok(names) => names,
                Err(err) => {
                    unsafe {
                        (fns.release_memory_info)(memory_info);
                        (fns.release_session)(session);
                        (fns.release_env)(env);
                    }
                    return Err(err);
                }
            };

            Ok(Self {
                module,
                fns,
                env,
                session,
                memory_info,
                input_names,
                output_names,
            })
        })();

        if init.is_err() {
            unsafe { FreeLibrary(module) };
        }
        init
    }

    pub fn input_names(&self) -> Vec<String> {
        self.input_names
            .iter()
            .map(|c| c.to_string_lossy().into_owned())
            .collect()
    }

    pub fn output_names(&self) -> Vec<String> {
        self.output_names
            .iter()
            .map(|c| c.to_string_lossy().into_owned())
            .collect()
    }

    /// Run a single `f32` input tensor through the model and return the first
    /// `f32` output tensor (shape + flattened data).
    pub fn run_f32(&mut self, input: &[f32], shape: &[i64]) -> io::Result<OrtFloatTensor> {
        let input_name = self
            .input_names
            .first()
            .ok_or_else(|| io::Error::other("ONNX model exposes no inputs"))?;
        let output_name = self
            .output_names
            .first()
            .ok_or_else(|| io::Error::other("ONNX model exposes no outputs"))?;

        let mut input_tensor: *mut c_void = ptr::null_mut();
        unsafe {
            self.fns.check((self.fns.create_tensor_with_data)(
                self.memory_info,
                input.as_ptr() as *mut c_void,
                std::mem::size_of_val(input),
                shape.as_ptr(),
                shape.len(),
                ONNX_TENSOR_ELEMENT_DATA_TYPE_FLOAT,
                &mut input_tensor,
            ))?;
        }

        let in_names = [input_name.as_ptr()];
        let in_vals = [input_tensor as *const c_void];
        let out_names = [output_name.as_ptr()];
        let mut out_vals: [*mut c_void; 1] = [ptr::null_mut()];

        let run_res = unsafe {
            self.fns.check((self.fns.run)(
                self.session,
                ptr::null(),
                in_names.as_ptr(),
                in_vals.as_ptr(),
                1,
                out_names.as_ptr(),
                1,
                out_vals.as_mut_ptr(),
            ))
        };
        unsafe { (self.fns.release_value)(input_tensor) };
        run_res?;

        let out_val = out_vals[0];
        if out_val.is_null() {
            return Err(io::Error::other("ONNX Runtime returned null output tensor"));
        }

        let extract = (|| -> io::Result<OrtFloatTensor> {
            let mut info: *mut c_void = ptr::null_mut();
            unsafe {
                self.fns
                    .check((self.fns.get_tensor_type_and_shape)(out_val, &mut info))?;
            }
            let shape_res = (|| -> io::Result<Vec<usize>> {
                let mut rank: usize = 0;
                unsafe {
                    self.fns
                        .check((self.fns.get_dimensions_count)(info, &mut rank))?;
                }
                let mut dims = vec![0_i64; rank];
                if rank > 0 {
                    unsafe {
                        self.fns
                            .check((self.fns.get_dimensions)(info, dims.as_mut_ptr(), rank))?;
                    }
                }
                dims.into_iter()
                    .map(|d| {
                        usize::try_from(d)
                            .map_err(|_| io::Error::other(format!("Invalid output dim {d}")))
                    })
                    .collect()
            })();
            unsafe { (self.fns.release_tensor_type_and_shape)(info) };
            let out_shape = shape_res?;

            let elem_count: usize = out_shape.iter().try_fold(1_usize, |acc, &d| {
                acc.checked_mul(d)
                    .ok_or_else(|| io::Error::other("Output tensor size overflow"))
            })?;

            let mut data_ptr: *mut c_void = ptr::null_mut();
            unsafe {
                self.fns
                    .check((self.fns.get_tensor_mutable_data)(out_val, &mut data_ptr))?;
            }
            if data_ptr.is_null() && elem_count > 0 {
                return Err(io::Error::other("Output tensor data pointer is null"));
            }
            let slice = if elem_count == 0 {
                &[]
            } else {
                // SAFETY: `out_val` is a valid float32 tensor with `elem_count` elements.
                unsafe { std::slice::from_raw_parts(data_ptr as *const f32, elem_count) }
            };
            Ok(OrtFloatTensor {
                shape: out_shape,
                data: slice.to_vec(),
            })
        })();

        unsafe { (self.fns.release_value)(out_val) };
        extract
    }
}

impl Drop for OrtSession {
    fn drop(&mut self) {
        // SAFETY: All handles were created by this `OrtSession` and released
        // strictly before unloading `onnxruntime.dll`.
        unsafe {
            (self.fns.release_memory_info)(self.memory_info);
            (self.fns.release_session)(self.session);
            (self.fns.release_env)(self.env);
            FreeLibrary(self.module);
        }
    }
}

unsafe fn read_io_names(
    fns: &OrtFns,
    session: *mut c_void,
) -> io::Result<(Vec<CString>, Vec<CString>)> {
    let mut allocator: *mut c_void = ptr::null_mut();
    unsafe { fns.check((fns.get_allocator_default)(&mut allocator))? };

    let mut in_count = 0usize;
    let mut out_count = 0usize;
    unsafe {
        fns.check((fns.session_get_input_count)(session, &mut in_count))?;
        fns.check((fns.session_get_output_count)(session, &mut out_count))?;
    }

    let mut inputs = Vec::with_capacity(in_count);
    for i in 0..in_count {
        let mut raw: *mut c_char = ptr::null_mut();
        unsafe {
            fns.check((fns.session_get_input_name)(
                session, i, allocator, &mut raw,
            ))?
        };
        let name = unsafe { CStr::from_ptr(raw).to_owned() };
        let _ = unsafe { fns.check((fns.allocator_free)(allocator, raw.cast())) };
        inputs.push(name);
    }

    let mut outputs = Vec::with_capacity(out_count);
    for i in 0..out_count {
        let mut raw: *mut c_char = ptr::null_mut();
        unsafe {
            fns.check((fns.session_get_output_name)(
                session, i, allocator, &mut raw,
            ))?
        };
        let name = unsafe { CStr::from_ptr(raw).to_owned() };
        let _ = unsafe { fns.check((fns.allocator_free)(allocator, raw.cast())) };
        outputs.push(name);
    }
    Ok((inputs, outputs))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn loads_local_yamnet_and_runs_16khz_inference_when_present() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../../vendor/ml")
            .canonicalize();
        let Ok(ml_dir) = root else {
            return;
        };
        let dll = ml_dir.join("onnxruntime.dll");
        let model = ml_dir.join("yamnet.onnx");
        if !dll.is_file() || !model.is_file() {
            return;
        }
        let mut session = OrtSession::load(&dll, &model, 4).unwrap();
        assert!(!session.input_names().is_empty());
        assert!(!session.output_names().is_empty());

        // Feed 10 seconds of 16 kHz mono audio (160,000 samples).
        let samples = vec![0.0_f32; 160_000];
        let out = session.run_f32(&samples, &[samples.len() as i64]).unwrap();
        assert_eq!(out.shape.len(), 2);
        assert_eq!(out.shape[1], 521);
        assert!(out.shape[0] >= 18);
    }
}
