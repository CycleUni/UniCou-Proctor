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

/// `allow_switch`: the exam permits other programs (a whitelist), so Alt+Tab / Alt+Esc must keep working. The Windows key,
/// Ctrl+Esc, Alt+F4 and similar stay blocked; keeping to the allowed programs is then enforced by focus checks.
pub fn should_block(vk: u32, m: Mods, allow_switch: bool) -> bool {
    match vk {
        VK_LWIN | VK_RWIN | VK_APPS | VK_SNAPSHOT => true,
        VK_TAB => m.alt && !allow_switch,                // Alt+Tab
        VK_ESCAPE => (m.alt && !allow_switch) || m.ctrl, // Alt+Esc; Ctrl+Esc opens Start
        VK_F4 => m.alt,                                  // Alt+F4 closes the exam window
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
        assert!(should_block(VK_LWIN, Mods::default(), false));
        assert!(should_block(VK_TAB, alt, false));
        assert!(should_block(VK_F4, alt, false));
        assert!(should_block(VK_ESCAPE, ctrl, false));
    }

    #[test]
    fn leaves_normal_typing_alone() {
        assert!(!should_block(VK_TAB, Mods::default(), false));
        assert!(!should_block(b'A' as u32, Mods { ctrl: true, ..Default::default() }, false));
        assert!(!should_block(VK_F4, Mods::default(), false));
    }

    #[test]
    fn whitelist_keeps_alt_tab_but_nothing_else_opens_up() {
        let alt = Mods { alt: true, ..Default::default() };
        assert!(!should_block(VK_TAB, alt, true));
        assert!(!should_block(VK_ESCAPE, alt, true));
        assert!(should_block(VK_LWIN, Mods::default(), true));
        assert!(should_block(VK_F4, alt, true));
        assert!(should_block(VK_ESCAPE, Mods { ctrl: true, ..Default::default() }, true));
    }
}
