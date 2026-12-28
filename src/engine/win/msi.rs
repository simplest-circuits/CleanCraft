//! Windows Installer queries for rule P-01.
//!
//! `MsiEnumProductsExW` with product code NULL, user SID NULL and the
//! contexts `MSIINSTALLCONTEXT_USERMANAGED | MSIINSTALLCONTEXT_USERUNMANAGED`,
//! then `MsiGetProductInfoExW` for the documented properties. Read-only.

use windows::Win32::System::ApplicationInstallationAndServicing::{
    INSTALLPROPERTY_INSTALLDATE, INSTALLPROPERTY_INSTALLEDPRODUCTNAME,
    INSTALLPROPERTY_INSTALLLOCATION, INSTALLPROPERTY_PUBLISHER, INSTALLPROPERTY_VERSIONSTRING,
    MSIINSTALLCONTEXT, MSIINSTALLCONTEXT_MACHINE, MSIINSTALLCONTEXT_USERMANAGED,
    MSIINSTALLCONTEXT_USERUNMANAGED, MsiEnumProductsExW, MsiGetProductInfoExW,
};
use windows::core::{PCWSTR, PWSTR};

use super::{ERROR_MORE_DATA, ERROR_NO_MORE_ITEMS, string_from_wide, wide};

/// One Windows Installer product installed for the current user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MsiProduct {
    /// Product code in braces.
    pub product_code: String,
    /// `InstalledProductName`.
    pub name: Option<String>,
    /// `VersionString`.
    pub version: Option<String>,
    /// `Publisher`.
    pub publisher: Option<String>,
    /// `InstallDate` (`YYYYMMDD`).
    pub install_date: Option<String>,
    /// `InstallLocation`.
    pub install_location: Option<String>,
}

fn property(code: &[u16; 39], context: MSIINSTALLCONTEXT, name: PCWSTR) -> Option<String> {
    let mut buf = vec![0u16; 512];
    for _ in 0..3 {
        let mut len = buf.len() as u32;
        // SAFETY: `code` is the NUL-terminated product code written by the
        // enumeration; `name` is a static NUL-terminated string; `buf` has
        // `len` writable units.
        let r = unsafe {
            MsiGetProductInfoExW(
                PCWSTR(code.as_ptr()),
                PCWSTR::null(),
                context,
                name,
                Some(PWSTR(buf.as_mut_ptr())),
                Some(&raw mut len),
            )
        };
        match r {
            0 => {
                let s = string_from_wide(&buf);
                return if s.is_empty() { None } else { Some(s) };
            }
            ERROR_MORE_DATA => buf.resize(len as usize + 2, 0),
            _ => return None,
        }
    }
    None
}

/// Lists the per-user Windows Installer products of the current user (P-01).
/// Per-machine products are not enumerated here.
pub fn user_products() -> Result<Vec<MsiProduct>, u32> {
    let contexts = (MSIINSTALLCONTEXT_USERMANAGED.0 | MSIINSTALLCONTEXT_USERUNMANAGED.0) as u32;
    let mut out = Vec::new();
    let mut index = 0u32;
    loop {
        let mut code = [0u16; 39];
        let mut context = MSIINSTALLCONTEXT::default();
        // SAFETY: NULL product code and SID select "all products of the
        // current user"; `code` has the documented 39 units; `context` is a
        // valid out pointer; the SID is not requested.
        let r = unsafe {
            MsiEnumProductsExW(
                PCWSTR::null(),
                PCWSTR::null(),
                contexts,
                index,
                Some(&mut code),
                Some(&raw mut context),
                None,
                None,
            )
        };
        match r {
            0 => {}
            ERROR_NO_MORE_ITEMS => break,
            other => {
                if out.is_empty() {
                    return Err(other);
                }
                break;
            }
        }
        out.push(MsiProduct {
            product_code: string_from_wide(&code),
            name: property(&code, context, INSTALLPROPERTY_INSTALLEDPRODUCTNAME),
            version: property(&code, context, INSTALLPROPERTY_VERSIONSTRING),
            publisher: property(&code, context, INSTALLPROPERTY_PUBLISHER),
            install_date: property(&code, context, INSTALLPROPERTY_INSTALLDATE),
            install_location: property(&code, context, INSTALLPROPERTY_INSTALLLOCATION),
        });
        index += 1;
    }
    Ok(out)
}

/// True if `MsiEnumProductsExW` reports this product code for the current
/// user or for the machine (P-05). Read-only.
pub fn product_known(product_code: &str) -> bool {
    let Ok(code) = wide(product_code) else {
        return false;
    };
    let contexts = (MSIINSTALLCONTEXT_USERMANAGED.0
        | MSIINSTALLCONTEXT_USERUNMANAGED.0
        | MSIINSTALLCONTEXT_MACHINE.0) as u32;
    // SAFETY: `code` is a NUL-terminated product code; the SID is NULL
    // (current user, and the machine context); no output is requested.
    let r = unsafe {
        MsiEnumProductsExW(
            PCWSTR(code.as_ptr()),
            PCWSTR::null(),
            contexts,
            0,
            None,
            None,
            None,
            None,
        )
    };
    r == 0
}
