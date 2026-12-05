//! The lab's own list of programs an exam may allow (e.g. the IDE for a programming exam), kept on the machine by IT
//! (`apps.json`). The server only *names* programs; what can actually be started, and from where, is decided here, so a
//! compromised server cannot make the agent run arbitrary files.
use crate::preflight::exe_name;
use serde::Deserialize;

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct AppEntry {
    /// Short name the exam refers to, e.g. "vscode".
    pub id: String,
    /// Executable file name used to recognise its windows and processes, e.g. "Code.exe".
    pub exe: String,
    /// Full path to start it from. Absent means "recognise only, never start".
    pub path: Option<String>,
    #[serde(default)]
    pub args: Vec<String>,
    /// Start it when the exam begins (default true when a path is given).
    #[serde(default = "yes")]
    pub autostart: bool,
}

fn yes() -> bool {
    true
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Catalog {
    #[serde(default)]
    pub apps: Vec<AppEntry>,
}

impl Catalog {
    pub fn parse(json: &str) -> Result<Catalog, String> {
        serde_json::from_str(json).map_err(|e| e.to_string())
    }

    /// Entries the exam allows. A name matches an entry's id or executable (case-insensitive).
    pub fn selected(&self, allowed: &[String]) -> Vec<&AppEntry> {
        self.apps.iter().filter(|a| allowed.iter().any(|n| n.eq_ignore_ascii_case(&a.id) || exe_name(n) == exe_name(&a.exe))).collect()
    }

    /// Executable names to treat as allowed: catalog ids become their executables, other names pass through.
    pub fn allowed_exes(&self, allowed: &[String]) -> Vec<String> {
        allowed
            .iter()
            .map(|n| self.apps.iter().find(|a| a.id.eq_ignore_ascii_case(n)).map(|a| exe_name(&a.exe)).unwrap_or_else(|| exe_name(n)))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cat() -> Catalog {
        Catalog::parse(
            r#"{"apps":[
              {"id":"vscode","exe":"Code.exe","path":"C:\\Apps\\Code.exe","args":["--disable-extensions"]},
              {"id":"excel","exe":"EXCEL.EXE"}
            ]}"#,
        )
        .unwrap()
    }

    #[test]
    fn selects_by_id_or_exe() {
        let c = cat();
        let ids: Vec<&str> = c.selected(&["VSCode".into(), "excel.exe".into(), "unknown".into()]).iter().map(|a| a.id.as_str()).collect();
        assert_eq!(ids, vec!["vscode", "excel"]);
    }

    #[test]
    fn ids_resolve_to_exes() {
        assert_eq!(cat().allowed_exes(&["vscode".into(), "Notepad.exe".into()]), vec!["code.exe", "notepad.exe"]);
    }

    #[test]
    fn rejects_bad_json_and_accepts_empty() {
        assert!(Catalog::parse("{").is_err());
        assert!(Catalog::parse("{}").unwrap().apps.is_empty());
    }

    #[test]
    fn entry_without_path_is_not_launchable() {
        let c = cat();
        assert!(c.selected(&["excel".into()])[0].path.is_none());
    }
}
