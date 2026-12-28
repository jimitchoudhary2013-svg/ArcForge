//! Non-Windows build, so the project can be developed and tested elsewhere.

use super::{LaunchError, ProcessGroup, SpawnRequest};
use std::process::{Child, Command, ExitStatus};

pub(super) fn spawn(request: &SpawnRequest) -> Result<Box<dyn ProcessGroup>, LaunchError> {
    let child = Command::new(&request.exe)
        .args(&request.args)
        .current_dir(&request.working_dir)
        .spawn()
        .map_err(|err| LaunchError::from_io(err, request))?;
    Ok(Box::new(ChildGroup { child, exit: None }))
}

struct ChildGroup {
    child: Child,
    exit: Option<ExitStatus>,
}

impl ProcessGroup for ChildGroup {
    fn is_alive(&mut self) -> bool {
        if self.exit.is_none() {
            self.exit = self.child.try_wait().ok().flatten();
        }
        self.exit.is_none()
    }

    fn starter_exited(&self) -> bool {
        self.exit.is_some()
    }

    fn exit_code(&self) -> Option<i64> {
        self.exit.and_then(|status| status.code()).map(i64::from)
    }

    fn kill(&mut self) -> Result<(), LaunchError> {
        let _ = self.child.kill();
        Ok(())
    }
}
