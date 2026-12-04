use ::laravel::console::{Console, command};
use ::laravel::container::Inject;

use crate::bouncer::{Bouncer, CleanOptions};
use crate::integration::db::DbLookup;
use crate::integration::provider::LookupHandle;

/// Delete abilities that are no longer in use.
#[command("bouncer:clean")]
pub async fn bouncer_clean(
    /// Delete abilities not assigned to anyone.
    #[arg(short, long)]
    unassigned: bool,
    /// Delete abilities for missing models.
    #[arg(short, long)]
    orphaned: bool,
    console: &mut Console,
    bouncer: Inject<Bouncer>,
    lookup: Inject<LookupHandle>,
) -> ::laravel::Result<()> {
    let lookup: &DbLookup = &lookup.0;
    let options = CleanOptions { unassigned, orphaned };
    let both = !unassigned && !orphaned;
    let report = bouncer
        .clean(options, lookup)
        .await
        .map_err(crate::integration::into_laravel_error)?;

    if unassigned || both {
        if report.unassigned > 0 {
            console.info(format!("Deleted {} unassigned abilities.", report.unassigned));
        } else {
            console.info("No unassigned abilities.");
        }
    }

    if orphaned || both {
        if report.orphaned > 0 {
            console.info(format!("Deleted {} orphaned abilities.", report.orphaned));
        } else {
            console.info("No orphaned abilities.");
        }
    }

    Ok(())
}
