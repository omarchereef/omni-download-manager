//! What makes a test build a different app from the real ODM.
pub const BETA: bool = cfg!(feature = "beta");

pub const NAME: &str = if BETA {
    "Omni Download Manager Beta"
} else {
    "Omni Download Manager"
};
/// The folder in %APPDATA%, and the name in the list of programs that start with Windows.
pub const SHORT: &str = if BETA { "ODM Beta" } else { "ODM" };
pub const ID: &str = if BETA {
    "com.omar.odm.beta"
} else {
    "com.omar.odm"
};

pub const REPO: &str = "omarchereef/omni-download-manager";
pub const SUPPORT_URL: &str = "https://ba9chich.com/en/omarcherifx33";
