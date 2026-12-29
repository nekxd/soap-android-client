//! Совместимость с Android 2.3.3 (API 10).
//!
//! Prebuilt `std` для 32-битных Android-целей Rust ссылается на несколько
//! функций bionic, появившихся только в API 12–18:
//!   • `posix_memalign` (API 12) — нужна стандартному аллокатору;
//!   • `getauxval` (API 18) — используется `std` на ARM;
//!   • `dl_iterate_phdr` — используется для раскрутки стека/backtrace.
//!
//! На старых прошивках этих символов нет в `libc.so`, и динамический
//! загрузчик Android отказался бы загрузить `libsoap_holo.so`. Поэтому для
//! 32-битных ARM/x86 мы предоставляем собственные реализации поверх
//! `memalign` (есть с API 3) и `/proc/self/auxv`. На Android 5.0+ libc
//! экспортирует оригиналы, но наши определения с теми же именами безопасны:
//! внутри библиотеки они либо совпадают по смыслу, либо используются только
//! как fallback.
//!
//! Модуль пуст на не-Android целях (desktop-сборка и тесты).

#![cfg(all(target_os = "android", target_pointer_width = "32"))]

use std::ffi::c_void;

extern "C" {
    /// Аллокатор с выравниванием из старого bionic (API 3+).
    fn memalign(alignment: usize, size: usize) -> *mut c_void;
}

/// Аналог `posix_memalign(3)` для bionic до API 12.
///
/// # Safety
/// `memptr` должен быть валидным указателем на указатель; освобождать
/// полученную память нужно через `free`.
#[no_mangle]
pub unsafe extern "C" fn posix_memalign(
    memptr: *mut *mut c_void,
    alignment: usize,
    size: usize,
) -> i32 {
    const EINVAL: i32 = 22;
    const ENOMEM: i32 = 12;
    if memptr.is_null() {
        return EINVAL;
    }
    let min_align = core::mem::size_of::<*mut c_void>();
    if alignment < min_align || !alignment.is_power_of_two() {
        return EINVAL;
    }
    let ptr = memalign(alignment, size);
    if ptr.is_null() {
        return ENOMEM;
    }
    *memptr = ptr;
    0
}

/// Обход загруженных ELF-объектов. На API 10 не используется по назначению:
/// `std` обращается к нему только при печати backtrace, а паника в релизе
/// собрана с `panic = "abort"`. Возвращаем 0 итераций.
///
/// # Safety
/// Указатели не разыменовываются.
#[no_mangle]
pub unsafe extern "C" fn dl_iterate_phdr(
    _callback: *mut c_void,
    _data: *mut c_void,
) -> i32 {
    0
}

/// Аналог `getauxval(3)` для ARM до API 18: читает `/proc/self/auxv`.
/// Это нужно `std` для определения свойств платформы (размер страницы,
/// HWCAP и т. п.).
#[cfg(target_arch = "arm")]
#[no_mangle]
pub extern "C" fn getauxval(kind: usize) -> usize {
    use std::sync::OnceLock;

    const AT_PAGESZ: usize = 6;
    const AT_CLKTCK: usize = 17;

    static AUXV: OnceLock<Vec<(usize, usize)>> = OnceLock::new();
    let table = AUXV.get_or_init(|| {
        let mut pairs: Vec<(usize, usize)> = Vec::new();
        if let Ok(data) = std::fs::read("/proc/self/auxv") {
            // Формат: пары (type, value) машинных слов (на 32-битном ARM — 4 байта).
            for chunk in data.chunks_exact(8) {
                let key = u32::from_ne_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]) as usize;
                let value = u32::from_ne_bytes([chunk[4], chunk[5], chunk[6], chunk[7]]) as usize;
                if key == 0 {
                    break;
                }
                pairs.push((key, value));
            }
        }
        pairs
    });

    if let Some((_, value)) = table.iter().find(|(key, _)| *key == kind) {
        return *value;
    }
    match kind {
        AT_PAGESZ => 4096,
        AT_CLKTCK => 100,
        _ => 0,
    }
}
