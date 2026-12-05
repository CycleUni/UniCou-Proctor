//! Which key combinations the low-level keyboard hook swallows during an exam. Pure decision so it can be tested;
//! the hook (Windows) only maps its event to these arguments. Ctrl+Alt+Del cannot be intercepted from user mode.

pub const VK_TAB: u32 = 0x09;
pub const VK_ESCAPE: u32 = 0x1B;
pub const VK_LWIN: u32 = 0x5B;
pub const VK_RWIN: u32 = 0x5C;
pub const VK_APPS: u32 = 0x5D;
pub const VK_F4: u32 = 0x73;
pub const VK_SNAPSHOT: u32 = 0x2C;

#[derive(Debug, Clone, Copy, Default)]
pub struct Mods {
    pub alt: bool,
    pub ctrl: bool,
    pub shift: bool,
}

pub fn should_block(vk: u32, m: Mods) -> bool {
    match vk {
        VK_LWIN | VK_RWIN | VK_APPS | VK_SNAPSHOT => true,
        VK_TAB => m.alt,              // Alt+Tab
        VK_ESCAPE => m.alt || m.ctrl, // Alt+Esc, Ctrl+Esc (Start menu); Ctrl+Shift+Esc is Task Manager
        VK_F4 => m.alt,               // Alt+F4 closes the exam window
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_switching_keys() {
        let alt = Mods { alt: true, ..Default::default() };
        let ctrl = Mods { ctrl: true, ..Default::default() };
        assert!(should_block(VK_LWIN, Mods::default()));
        assert!(should_block(VK_TAB, alt));
        assert!(should_block(VK_F4, alt));
        assert!(should_block(VK_ESCAPE, ctrl));
    }

    #[test]
    fn leaves_normal_typing_alone() {
        assert!(!should_block(VK_TAB, Mods::default()));
        assert!(!should_block(b'A' as u32, Mods { ctrl: true, ..Default::default() }));
        assert!(!should_block(VK_F4, Mods::default()));
    }
}
