//! Groups of people: a shared mail address, and a way to split up the schedule.
use crate::auth::valid_username;
use crate::error::{fail, Res};
use crate::store::*;
use crate::util::required;
use serde::Deserialize;

#[derive(Deserialize)]
pub struct GroupInput {
    pub name: String,
    /// The part before the @.
    pub address: String,
    #[serde(default)]
    pub color: u8,
    #[serde(default)]
    pub members: Vec<u64>,
}

/// All groups by name.
pub fn list(tx: &impl Tx) -> Res<Vec<Group>> {
    let mut v = tx.all::<Group>(GROUPS)?;
    v.sort_by_key(|g| g.name.to_lowercase());
    Ok(v)
}

pub fn by_address(tx: &impl Tx, address: &str) -> Res<Option<Group>> {
    Ok(tx.all::<Group>(GROUPS)?.into_iter().find(|g| g.address == address))
}

/// Creates a group, or replaces group `edit`.
pub fn save(tx: &impl WriteTx, input: GroupInput, edit: Option<u64>) -> Res<()> {
    if edit.is_some_and(|id| !matches!(tx.raw(GROUPS, id), Ok(Some(_)))) {
        return Err(fail(404, "That group no longer exists."));
    }
    let name = required(&input.name, 60, "The name")?;
    let address = valid_username(&input.address)?;
    if let Some(u) = tx.user_by_name(&address)? {
        return Err(fail(409, format!("“{address}” is already the address of {}.", u.name)));
    }
    for g in list(tx)?.iter().filter(|g| Some(g.id) != edit) {
        if g.address == address {
            return Err(fail(409, format!("“{address}” is already the address of the group {}.", g.name)));
        }
        if g.name.to_lowercase() == name.to_lowercase() {
            return Err(fail(409, format!("There is already a group called {}.", g.name)));
        }
    }
    let mut members = input.members;
    members.sort_unstable();
    members.dedup();
    for id in &members {
        tx.user(*id)?;
    }
    let id = match edit {
        Some(id) => id,
        None => tx.next_id()?,
    };
    tx.put(GROUPS, id, &Group { id, name, address, color: input.color % 8, members })
}

/// Puts a person in exactly these groups.
pub fn set_groups(tx: &impl WriteTx, user: u64, groups: &[u64]) -> Res<()> {
    let all = tx.all::<Group>(GROUPS)?;
    if groups.iter().any(|id| !all.iter().any(|g| g.id == *id)) {
        return Err(fail(404, "That group no longer exists."));
    }
    for mut g in all {
        let (is, should) = (g.members.contains(&user), groups.contains(&g.id));
        if is != should {
            g.members.retain(|m| *m != user);
            if should {
                g.members.push(user);
            }
            tx.put(GROUPS, g.id, &g)?;
        }
    }
    Ok(())
}
