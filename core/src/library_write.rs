use crate::*;
use rusqlite::Transaction;

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum LibraryWrite {
    AssignAgent(TaskWrite),
    Convert(Conversion),
    Task {
        project: Option<String>,
        write: TaskWrite,
    },
    ReorderView(ReorderView),
    CreateArea(CreateArea),
    ChangeArea(ChangeArea),
    CreateProject(CreateProject),
    CloseProject(CloseProject),
    SetProjectArea(SetProjectArea),
    Manage(String, Management),
    Policies(SetInactivityPolicy, Option<(String, RetentionPreview)>),
    Retention(String, RetentionPreview),
    Review {
        area: Option<String>,
        op: String,
        command: ReviewCommand,
        draws: Vec<u64>,
    },
}

impl LibraryWrite {
    pub(crate) fn project_management(&self) -> bool {
        matches!(
            self,
            Self::CreateProject(_)
                | Self::SetProjectArea(_)
                | Self::CloseProject(_)
                | Self::Manage(
                    _,
                    Management::RenameProject { .. } | Management::ReopenProject { .. }
                )
        )
    }

    pub fn operation_id(&self) -> &str {
        match self {
            Self::Convert(c) => c.operation_id(),
            Self::Task { write, .. } | Self::AssignAgent(write) => write.operation_id(),
            Self::ReorderView(r) => &r.operation_id,
            Self::CreateArea(a) => &a.operation_id,
            Self::ChangeArea(a) => &a.operation_id,
            Self::CreateProject(p) => &p.operation_id,
            Self::CloseProject(p) => &p.operation_id,
            Self::SetProjectArea(p) => &p.operation_id,
            Self::Policies(p, _) => &p.operation_id,
            Self::Manage(op, _) | Self::Retention(op, _) | Self::Review { op, .. } => op,
        }
    }

    pub(crate) fn deletion(&self) -> bool {
        matches!(
            self,
            Self::Task {
                write: TaskWrite::Delete(_),
                ..
            }
        )
    }

    pub(crate) fn execute(
        self,
        tx: &Transaction,
        access: Access,
        now: i64,
    ) -> Result<(WriteReceipt, Changes)> {
        if let Self::Task { project, write } = self {
            write.check_scope(tx, access, project.as_deref())?;
            return write.execute(tx, access, now, project.as_deref());
        }
        if !matches!(access, Access::Owner)
            && !(matches!(access, Access::Agent)
                && self.project_management()
                && participants::is_library_agent(tx)?)
        {
            let used = tx
                .prepare("SELECT 1 FROM changes WHERE operation_id=?")?
                .exists([self.operation_id()])?;
            return Err(if used {
                Error::OperationConflict
            } else {
                Error::Denied
            });
        }
        let seq = match self {
            Self::AssignAgent(write) => {
                if !write.assigns_agent(tx)? {
                    return Err(Error::Denied);
                }
                write.check_scope(tx, access, None)?;
                return write.execute(tx, access, now, None);
            }
            Self::Convert(c) => c.apply(tx, now)?,
            Self::Task { .. } => unreachable!(),
            Self::ReorderView(r) => r.apply(tx, now)?,
            Self::CreateArea(a) => Library::create_place(
                tx,
                access,
                &a.operation_id,
                &a.id,
                &a.name,
                PlaceKind::Area,
                now,
            )?,
            Self::CreateProject(p) => Library::create_place(
                tx,
                access,
                &p.operation_id,
                &p.id,
                &p.name,
                PlaceKind::Project(p.area_id),
                now,
            )?,
            Self::ChangeArea(a) => Library::apply_change_area(tx, access, a, now)?,
            Self::CloseProject(p) => Library::apply_close_project(tx, access, p, now)?,
            Self::SetProjectArea(p) => Library::apply_set_project_area(tx, access, p, now)?,
            Self::Manage(op, m) => Library::apply_manage(tx, access, &op, m, now)?,
            Self::Policies(policy, retention) => {
                let seq = Library::apply_policy(tx, access, policy, now)?;
                if let Some((op, plan)) = retention {
                    Library::apply_retention(tx, access, &op, &plan, now)?;
                }
                seq
            }
            Self::Retention(op, plan) => Library::apply_retention(tx, access, &op, &plan, now)?,
            Self::Review {
                area,
                op,
                command,
                draws,
            } => {
                let mut draws = draws.into_iter();
                Library::apply_review(tx, access, area.as_deref(), &op, command, now, || {
                    draws.next().unwrap_or_default()
                })?
            }
        };
        Ok((
            WriteReceipt {
                state: SaveResult::Accepted,
                sequence: Some(seq),
                revision: None,
            },
            Changes::Snapshot,
        ))
    }
}

impl Library {
    pub(crate) fn owner_change(
        &mut self,
        access: Access,
        write: LibraryWrite,
        now: i64,
    ) -> Result<i64> {
        let receipt = self.write_library(access, write, now)?;
        receipt.saved()?;
        Ok(receipt.sequence.unwrap_or_default())
    }
}
