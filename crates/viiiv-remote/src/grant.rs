use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use viiiv_host::{ProjectId, Role, ScriptKey};

/// What a device can see at all.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "ids", rename_all = "camelCase")]
pub enum Scope {
    /// Also those that are made later.
    AllProjects,
    /// With all of their scripts, also those that are made later.
    Projects(BTreeSet<ProjectId>),
    Scripts(BTreeSet<ScriptKey>),
}

/// What a person has allowed one device. Everything else is refused.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Grant {
    pub role: Role,
    pub scope: Scope,
}

impl Grant {
    /// What every paired device could do before devices had grants.
    pub(crate) fn everything() -> Self {
        Self {
            role: Role::Owner,
            scope: Scope::AllProjects,
        }
    }

    pub(crate) fn is_empty(&self) -> bool {
        match &self.scope {
            Scope::AllProjects => false,
            Scope::Projects(projects) => projects.is_empty(),
            Scope::Scripts(scripts) => scripts.is_empty(),
        }
    }

    pub(crate) fn allows(&self, key: &ScriptKey) -> bool {
        match &self.scope {
            Scope::AllProjects => true,
            Scope::Projects(projects) => projects.contains(&key.project),
            Scope::Scripts(scripts) => scripts.contains(key),
        }
    }

    /// Whether it names the script itself, rather than a project around it.
    pub(crate) fn names(&self, key: &ScriptKey) -> bool {
        matches!(&self.scope, Scope::Scripts(scripts) if scripts.contains(key))
    }

    /// Whether the device may know that the project exists.
    pub(crate) fn sees(&self, project: &ProjectId) -> bool {
        match &self.scope {
            Scope::Scripts(scripts) => scripts.iter().any(|key| key.project == *project),
            _ => self.may_create_script(project),
        }
    }

    pub(crate) fn may_create_script(&self, project: &ProjectId) -> bool {
        match &self.scope {
            Scope::AllProjects => true,
            Scope::Projects(projects) => projects.contains(project),
            Scope::Scripts(_) => false,
        }
    }

    /// A device that is held to single scripts could not see what it makes.
    pub(crate) fn may_create_project(&self) -> bool {
        self.role == Role::Owner && !matches!(self.scope, Scope::Scripts(_))
    }

    /// Whether the device renames and deletes what is in the project, and sees the files that a person has put there.
    pub(crate) fn may_organize(&self, project: &ProjectId) -> bool {
        self.role == Role::Owner && self.may_create_script(project)
    }

    /// The plugins, the app and the account of the PC.
    pub(crate) fn may_manage(&self) -> bool {
        self.role == Role::Owner
    }
}
