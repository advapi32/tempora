//! Queries Windows Installer registrations for installed component key paths.

use std::collections::HashSet;
use std::ptr::null;

use windows_sys::Win32::Foundation::{ERROR_NO_MORE_ITEMS, ERROR_SUCCESS};
use windows_sys::Win32::System::ApplicationInstallationAndServicing::{
    INSTALLSTATE_LOCAL, INSTALLSTATE_MOREDATA, MSIINSTALLCONTEXT, MSIINSTALLCONTEXT_MACHINE,
    MSIINSTALLCONTEXT_USERMANAGED, MSIINSTALLCONTEXT_USERUNMANAGED, MsiEnumClientsExW,
    MsiEnumComponentsExW, MsiGetComponentPathExW,
};

use super::installed::MsiComponentPaths;

pub(super) const MACHINE: MSIINSTALLCONTEXT = MSIINSTALLCONTEXT_MACHINE;
pub(super) const CURRENT_USER: MSIINSTALLCONTEXT =
    MSIINSTALLCONTEXT_USERMANAGED | MSIINSTALLCONTEXT_USERUNMANAGED;

/// One pass per requested context, on the same thread. Resolves paths only for requested
/// product codes. A null SID limits per-user enumeration to the account running Tempora.
pub(super) fn component_paths(
    context: MSIINSTALLCONTEXT,
    products: &HashSet<String>,
) -> MsiComponentPaths {
    let mut paths = MsiComponentPaths::default();
    let mut clients_complete = true;
    let mut component = [0u16; 39];
    for index in 0.. {
        // SAFETY: the component buffer has room for a 38-unit GUID and its NUL. All unused
        // outputs are null and a null input SID asks for the caller's context.
        let status = unsafe {
            MsiEnumComponentsExW(
                null(),
                context as u32,
                index,
                component.as_mut_ptr(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        if status != ERROR_SUCCESS {
            paths.complete = status == ERROR_NO_MORE_ITEMS && clients_complete;
            break;
        }
        let mut product = [0u16; 39];
        for client in 0.. {
            let mut installed_context = 0;
            // SAFETY: `component` contains the NUL-terminated GUID from the previous call.
            // The product buffer has 39 units and the context pointer is writable.
            let status = unsafe {
                MsiEnumClientsExW(
                    component.as_ptr(),
                    null(),
                    context as u32,
                    client,
                    product.as_mut_ptr(),
                    &mut installed_context,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                )
            };
            if status != ERROR_SUCCESS {
                clients_complete &= status == ERROR_NO_MORE_ITEMS;
                break;
            }
            let Ok(code) = String::from_utf16(&product[..38]) else {
                continue;
            };
            let code = code.to_ascii_uppercase();
            if products.contains(&code)
                && let Some(path) = component_path(&product, &component, installed_context)
            {
                paths.files.entry(code).or_default().push(path);
            }
        }
    }
    paths
}

fn component_path(
    product: &[u16; 39],
    component: &[u16; 39],
    context: MSIINSTALLCONTEXT,
) -> Option<String> {
    let read = |buffer: &mut [u16], size: &mut u32| {
        *size = buffer.len() as u32;
        // SAFETY: both GUIDs are NUL-terminated. The buffer has `size` writable units and
        // `size` is a valid in/out pointer. The null SID selects the current user or machine.
        unsafe {
            MsiGetComponentPathExW(
                product.as_ptr(),
                component.as_ptr(),
                null(),
                context,
                buffer.as_mut_ptr(),
                size,
            )
        }
    };
    let mut size = 0;
    let mut buffer = [0u16; 260];
    match read(&mut buffer, &mut size) {
        INSTALLSTATE_LOCAL => String::from_utf16(buffer.get(..size as usize)?).ok(),
        INSTALLSTATE_MOREDATA if size < 32_768 => {
            let mut buffer = vec![0; size as usize + 1];
            (read(&mut buffer, &mut size) == INSTALLSTATE_LOCAL)
                .then(|| String::from_utf16(buffer.get(..size as usize)?).ok())
                .flatten()
        }
        _ => None,
    }
}
