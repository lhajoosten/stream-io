//! Require a local owner-only NTFS ACL. Never change existing permissions.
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

// The returned SID borrows the caller's aligned token buffer.
fn current_user(user: &mut MaybeUninit<User>) -> Option<PSID> {
    let mut handle = 0;
    // SAFETY: the pseudo process handle is borrowed, the output points to
    // writable HANDLE storage. On success transfer the new token handle once.
    let token = unsafe {
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut handle) == 0 {
            return None;
        }
        OwnedHandle::from_raw_handle(handle as _)
    };
    let mut size = 0;
    // SAFETY: aligned TOKEN_USER plus space for a maximum-length SID. Read
    // only the initialized header on success.
    unsafe {
        (GetTokenInformation(
            token.as_raw_handle() as _,
            TokenUser,
            user.as_mut_ptr().cast(),
            size_of::<User>() as u32,
            &mut size,
        ) != 0)
            .then(|| (*user.as_ptr()).token.User.Sid)
    }
}

/// SAFETY: sid must point to a complete, validated SID for the duration of this call.
unsafe fn current_user_matches(sid: PSID) -> bool {
    let mut user = MaybeUninit::uninit();
    // SAFETY: both SID buffers outlive EqualSid.
    current_user(&mut user).is_some_and(|ours| unsafe { EqualSid(ours, sid) != 0 })
}

/// Create a new directory with a protected DACL from its first instant.
/// On an existing directory the caller can only verify, never repair, its ACL.
#[cfg(feature = "private-directory")]
pub fn create_private(path: &Path) -> bool {
    use windows_sys::Win32::{
        Security::{
            ACL_REVISION, AddAccessAllowedAceEx, InitializeAcl, InitializeSecurityDescriptor,
            SE_DACL_PROTECTED, SECURITY_ATTRIBUTES, SECURITY_DESCRIPTOR,
            SetSecurityDescriptorControl, SetSecurityDescriptorDacl, SetSecurityDescriptorOwner,
        },
        Storage::FileSystem::{CreateDirectoryW, FILE_ALL_ACCESS},
        System::SystemServices::SECURITY_DESCRIPTOR_REVISION,
    };
    let mut user = MaybeUninit::uninit();
    let Some(sid) = current_user(&mut user) else {
        return false;
    };
    let name: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
    let mut words = [0u32; 32];
    let acl = words.as_mut_ptr().cast();
    let mut buffer = MaybeUninit::<SECURITY_DESCRIPTOR>::uninit();
    let descriptor = buffer.as_mut_ptr().cast();
    let attributes = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: descriptor,
        bInheritHandle: 0,
    };
    // SAFETY: the aligned 128-byte ACL fits its header and one allowed
    // ACE with a maximum-length SID. The absolute descriptor is initialized
    // before setters run. Its ACL, token buffer, attributes and NUL-terminated
    // path stay live through synchronous CreateDirectoryW. No handles escape.
    unsafe {
        InitializeAcl(acl, size_of_val(&words) as u32, ACL_REVISION) != 0
            && AddAccessAllowedAceEx(
                acl,
                ACL_REVISION,
                OBJECT_INHERIT_ACE | CONTAINER_INHERIT_ACE,
                FILE_ALL_ACCESS,
                sid,
            ) != 0
            && InitializeSecurityDescriptor(descriptor, SECURITY_DESCRIPTOR_REVISION) != 0
            && SetSecurityDescriptorOwner(descriptor, sid, 0) != 0
            && SetSecurityDescriptorDacl(descriptor, 1, acl, 0) != 0
            && SetSecurityDescriptorControl(descriptor, SE_DACL_PROTECTED, SE_DACL_PROTECTED) != 0
            && CreateDirectoryW(name.as_ptr(), &attributes) != 0
    }
}

pub fn owner_only(path: &Path) -> bool {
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
    // SAFETY: the OS returned this descriptor and the ACL borrows it.
    let ok = unsafe { owner_acl(acl, meta.is_dir()) };
    unsafe { LocalFree(descriptor) };
    ok
}

/// SAFETY: the ACL must remain valid for this call and belong to the returned descriptor.
unsafe fn owner_acl(acl: *mut ACL, is_dir: bool) -> bool {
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
        single
            && (*ace).Header.AceType as u32 == ACCESS_ALLOWED_ACE_TYPE
            // Header + mask + minimum SID, then its count of subauthorities.
            && (*ace).Header.AceSize >= 16
            && (*ace).Header.AceSize as usize >= 16 + 4 * (*entry.cast::<u8>().add(9) as usize)
            && (*ace).Header.AceFlags as u32 & INHERIT_ONLY_ACE == 0
            && (!is_dir || (*ace).Header.AceFlags as u32 & inherit == inherit)
            && current_user_matches((&raw mut (*ace).SidStart).cast())
    }
}
