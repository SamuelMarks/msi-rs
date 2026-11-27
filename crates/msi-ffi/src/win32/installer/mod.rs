//! Installer session, execution, verification, path, and transaction Win32 `stdcall` API endpoints.

pub mod execution;
pub mod open;
pub mod paths;
pub mod transactions;
pub mod verification;

pub use execution::*;
pub use open::*;
pub use paths::*;
pub use transactions::*;
pub use verification::*;

#[cfg(test)]
mod test_helpers_0;
#[cfg(test)]
mod tests_0_0;
#[cfg(test)]
mod tests_0_1;
#[cfg(test)]
mod tests_0_2;
#[cfg(test)]
mod tests_1_0;
