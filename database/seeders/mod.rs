use laravel::db::seeder;

/// Default seeder of the application. The first administrator is created with `gp247:admin-create`, which
/// asks for the password instead of seeding a known one.
#[seeder(default, without_events)]
pub async fn database() -> laravel::Result<()> {
    Ok(())
}
