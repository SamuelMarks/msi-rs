//! Product, Component, Feature, and User Info Registry Enumeration Win32 `stdcall` API endpoints.

mod ansi_wide_thunks;
pub mod component_clients;
pub mod component_paths;
pub mod feature_usage;
pub mod product_enum;
pub mod user_info;

pub use component_clients::*;
pub use component_paths::*;
pub use feature_usage::*;
pub use product_enum::*;
pub use user_info::*;

#[cfg(test)]
mod test_helpers_0;
#[cfg(test)]
mod tests_0_0;
#[cfg(test)]
mod tests_0_1;
#[cfg(test)]
mod tests_1_0;
#[cfg(test)]
mod tests_1_1;
#[cfg(test)]
mod tests_1_2;
