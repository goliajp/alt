//! What making an account is asked with.

#[derive(alt_args::Args)]
pub(crate) struct AccountCreate {
    #[arg(long)]
    pub(crate) login: String,
    #[arg(long)]
    pub(crate) display_name: String,
    /// human, agent or service
    #[arg(long, default_value = "human")]
    pub(crate) kind: String,
    #[arg(long)]
    pub(crate) administrator: bool,
    /// The person an agent account stands under, by id or login name
    #[arg(long)]
    pub(crate) parent: Option<String>,
    /// The account does not sign in with a password, and none is read
    #[arg(long)]
    pub(crate) no_password: bool,
    /// Take a login name that is kept from everyone else
    #[arg(long)]
    pub(crate) reserved_name: bool,
    /// The actor whose tokens and grants become the account's, as the one the
    /// instance was bootstrapped with; without it the account goes by its own id
    #[arg(long)]
    pub(crate) principal: Option<String>,
}
