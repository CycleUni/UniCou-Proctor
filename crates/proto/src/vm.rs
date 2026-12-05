//! Virtual-machine detection from facts the Windows layer collects. A host running Hyper-V/VBS also reports the
//! Microsoft hypervisor, so that vendor alone is NOT a VM; it only counts together with a virtual BIOS identity.

/// `hypervisor_vendor`: the 12-byte CPUID leaf 0x40000000 string, when the hypervisor bit is set.
pub fn is_vm(hypervisor_vendor: Option<&str>, bios_manufacturer: &str, bios_product: &str) -> bool {
    const VENDORS: &[&str] = &["VMwareVMware", "VBoxVBoxVBox", "KVMKVMKVM", "XenVMMXenVMM", "prl hyperv", "TCGTCGTCGTCG", "bhyve bhyve"];
    if let Some(v) = hypervisor_vendor {
        let v = v.trim_matches('\0');
        if VENDORS.iter().any(|x| v.starts_with(x.trim())) {
            return true;
        }
    }
    let ident = format!("{} {}", bios_manufacturer, bios_product).to_ascii_lowercase();
    ["vmware", "virtualbox", "innotek", "qemu", "xen", "parallels", "bochs", "kvm"].iter().any(|k| ident.contains(k))
        || (ident.contains("microsoft") && ident.contains("virtual machine"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_common_hypervisors() {
        assert!(is_vm(Some("VMwareVMware"), "Dell Inc.", "Latitude"));
        assert!(is_vm(Some("KVMKVMKVM\0\0\0"), "", ""));
        assert!(is_vm(None, "innotek GmbH", "VirtualBox"));
        assert!(is_vm(None, "Microsoft Corporation", "Virtual Machine"));
    }

    #[test]
    fn hyperv_host_with_vbs_is_not_a_vm() {
        assert!(!is_vm(Some("Microsoft Hv"), "Dell Inc.", "OptiPlex 7090"));
        assert!(!is_vm(None, "HP", "ProDesk 600"));
    }
}
