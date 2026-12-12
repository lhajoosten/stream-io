//! webpki verifies EKU, chain, name and time. On Windows also require the
//! separate Key Usage extension to authorize only digital signatures.
use windows_sys::Win32::Security::Cryptography::{
    CERT_DIGITAL_SIGNATURE_KEY_USAGE, CertCreateCertificateContext, CertFreeCertificateContext,
    CertGetIntendedKeyUsage, X509_ASN_ENCODING,
};

pub(super) fn signature_only(der: &[u8]) -> bool {
    let Ok(len) = u32::try_from(der.len()) else {
        return false;
    };
    let mut usage = [0u8; 2];
    // SAFETY: the bounded DER slice remains valid during synchronous parsing.
    // The returned context owns its CERT_INFO until our single release below.
    // The output pointer has exactly two writable bytes. No store lookup,
    // trust modification, callbacks or ownership transfer to another thread.
    unsafe {
        let cert = CertCreateCertificateContext(X509_ASN_ENCODING, der.as_ptr(), len);
        if cert.is_null() {
            return false;
        }
        let found = CertGetIntendedKeyUsage(
            X509_ASN_ENCODING,
            (*cert).pCertInfo,
            usage.as_mut_ptr(),
            usage.len() as u32,
        );
        CertFreeCertificateContext(cert);
        found != 0 && usage == [CERT_DIGITAL_SIGNATURE_KEY_USAGE as u8, 0]
    }
}
