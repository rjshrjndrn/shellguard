//! Cut a command line into the commands the shell runs, and judge parts by rule.

/// Commands the shell runs one after another (&& || ; newline at top level).
pub fn split_chain(_command: &str) -> Vec<String> {
    todo!("step 4")
}

/// Cannot change anything on its own: its model score is ignored.
pub fn harmless(_part: &str) -> bool {
    todo!("step 4")
}

/// Deletes or overwrites data: flagged 1.0 without asking the model.
pub fn destructive(_part: &str) -> bool {
    todo!("step 4")
}

/// Bodies of heredocs fed to a shell (bash <<EOF): those are scripts.
pub fn shell_heredocs(_part: &str) -> Vec<String> {
    todo!("step 4")
}
