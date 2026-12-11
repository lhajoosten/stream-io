//! Require a local owner-provisioned NTFS ACL. Never change OS permissions.
use std::{
    mem::{MaybeUninit, size_of},
    os::windows::{
        ffi::OsStrExt,
        fs::MetadataExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    path::Path,
    ptr::null_mut,
};
use windows_sys::Win32::{
    Foundation::{LocalFree, PSID},
    Security::{
        ACCESS_ALLOWED_ACE, ACL,
        Authorization::{GetNamedSecurityInfoW, SE_FILE_OBJECT},
        CONTAINER_INHERIT_ACE, DACL_SECURITY_INFORMATION, EqualSid, GetAce, GetTokenInformation,
        INHERIT_ONLY_ACE, IsValidAcl, OBJECT_INHERIT_ACE, TOKEN_QUERY, TOKEN_USER, TokenUser,
    },
    System::{
        SystemServices::ACCESS_ALLOWED_ACE_TYPE,
        Threading::{GetCurrentProcess, OpenProcessToken},
    },
};

#[repr(C)]
struct User {
    token: TOKEN_USER,
    // SECURITY_MAX_SID_SIZE: two header DWORDs and 15 subauthorities.
    sid: [u8; 68],
}

/// SAFETY: sid must point to a complete, validated SID for the duration of this call.
unsafe fn current_user_matches(sid: PSID) -> bool {
    let mut handle = 0;
    // SAFETY: the pseudo process handle is borrowed, the output points to
    // writable HANDLE storage. On success transfer the new token handle once.
    let token = unsafe {
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut handle) == 0 {
            return false;
        }
        OwnedHandle::from_raw_handle(handle as _)
    };
    let mut user = MaybeUninit::<User>::uninit();
    let mut size = 0;
    // SAFETY: aligned TOKEN_USER plus space for a maximum-length SID. Read
    // only the initialized header on success. Both SID buffers outlive
    // EqualSid: the token information above and the descriptor held by caller.
    unsafe {
        GetTokenInformation(
            token.as_raw_handle() as _,
            TokenUser,
            user.as_mut_ptr().cast(),
            size_of::<User>() as u32,
            &mut size,
        ) != 0
            && EqualSid((*user.as_ptr()).token.User.Sid, sid) != 0
    }
}

pub(super) fn owner_only(path: &Path) -> bool {
    let Ok(meta) = path.symlink_metadata() else {
        return false;
    };
    const REPARSE_POINT: u32 = 0x400;
    if meta.file_attributes() & REPARSE_POINT != 0 {
        return false;
    }
    let name: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
    let mut descriptor = null_mut();
    let mut acl: *mut ACL = null_mut();
    // SAFETY: NUL-terminated path and valid output slots. Only a DACL is
    // requested. The returned DACL and ACE borrow the local allocation
    // until the single LocalFree below. No callbacks or pointers escape.
    let result = unsafe {
        GetNamedSecurityInfoW(
            name.as_ptr(),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION,
            null_mut(),
            null_mut(),
            &mut acl,
            null_mut(),
            &mut descriptor,
        )
    };
    if result != 0 {
        return false;
    }
    let mut entry = null_mut();
    // SAFETY: the OS returned this descriptor. A validated ACL, single ACE,
    // successful GetAce and exact ACCESS_ALLOWED_ACE type establish the layout
    // of the inline SID. No descriptor memory is retained or modified.
    unsafe {
        let single = !acl.is_null()
            && IsValidAcl(acl) != 0
            && (*acl).AceCount == 1
            && GetAce(acl, 0, &mut entry) != 0;
        let ace = entry.cast::<ACCESS_ALLOWED_ACE>();
        let inherit = OBJECT_INHERIT_ACE | CONTAINER_INHERIT_ACE;
        let ok = single
            && (*ace).Header.AceType as u32 == ACCESS_ALLOWED_ACE_TYPE
            // Header + mask + minimum SID, then its count of subauthorities.
            && (*ace).Header.AceSize >= 16
            && (*ace).Header.AceSize as usize >= 16 + 4 * (*entry.cast::<u8>().add(9) as usize)
            && (*ace).Header.AceFlags as u32 & INHERIT_ONLY_ACE == 0
            && (!meta.is_dir() || (*ace).Header.AceFlags as u32 & inherit == inherit)
            && current_user_matches((&raw mut (*ace).SidStart).cast());
        LocalFree(descriptor);
        ok
    }
}
