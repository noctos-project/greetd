use std::env;

fn main() {
    //TODO: expand this
    println!("cargo:rustc-link-lib=pam");

    // The numbers and the layout below are Linux-PAM's.  Solaris PAM (Solaris,
    // illumos) defines the same names with different values and passes the
    // conversation's messages differently; `solaris_pam` selects its set.
    // PAM_SYS_SOLARIS_ABI=1 selects it on any host, to type-check that set.
    println!("cargo:rustc-check-cfg=cfg(solaris_pam)");
    println!("cargo:rerun-if-env-changed=PAM_SYS_SOLARIS_ABI");
    let os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let solaris = os == "illumos" || os == "solaris";
    if solaris || env::var_os("PAM_SYS_SOLARIS_ABI").is_some() {
        println!("cargo:rustc-cfg=solaris_pam");
    }
    if os == "linux" {
        println!("cargo:rustc-link-lib=pam_misc");
    }
}
