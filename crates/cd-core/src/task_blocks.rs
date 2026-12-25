//! Tasks' Manage Blocks (FormTaskListBlocks): the user's subscribed task lists (and their lists down to the leaves,
//! with every list above them) as a tree with check boxes; a checked list's tasks don't pop up. Saved as the user's
//! TaskListBlock preferences (UserOdPrefs.Sync), with the UserOdPrefs signal when anything changed.
use crate::{Result, Session};
use cd_model::*;
use std::collections::HashMap;

/// A list in the tree.
#[derive(Clone, Debug, Default)]
pub struct BlockNode {
    pub task_list_num: i64,
    pub descript: String,
    pub checked: bool,
    pub children: Vec<BlockNode>,
}

/// The window.
#[derive(Clone, Debug, Default)]
pub struct TaskBlocks {
    pub roots: Vec<BlockNode>,
    /// The user's TaskListBlock rows as loaded (all of them), and the first per list.
    db: Vec<UserOdPref>,
    first: HashMap<i64, i64>,
}

impl BlockNode {
    /// RecursiveSetAllChecked.
    pub fn set_all(&mut self, on: bool) {
        for c in &mut self.children {
            c.set_all(on);
        }
        self.checked = on;
    }

    fn walk<'a>(&'a self, out: &mut Vec<&'a BlockNode>) {
        // SetBlockedPrefsRecursive: children before the node.
        for c in &self.children {
            c.walk(out);
        }
        out.push(self);
    }
}

/// treeSubscriptions_AfterCheck for a node toggled at `path` (indexes from the roots): its lists below follow it,
/// then each list above is checked exactly when all its lists below are.
pub fn toggle(roots: &mut [BlockNode], path: &[usize]) {
    fn node<'a>(roots: &'a mut [BlockNode], path: &[usize]) -> &'a mut BlockNode {
        let mut n = &mut roots[path[0]];
        for &i in &path[1..] {
            n = &mut n.children[i];
        }
        n
    }
    let on = {
        let n = node(roots, path);
        let on = !n.checked;
        n.set_all(on);
        on
    };
    let _ = on;
    for depth in (1..path.len()).rev() {
        let p = node(roots, &path[..depth]);
        p.checked = p.children.iter().all(|c| c.checked);
    }
}

fn sort_tree(nodes: &mut [BlockNode]) {
    // TreeView.Sort: alphabetical by the node's text at every level.
    nodes.sort_by(|a, b| a.descript.to_lowercase().cmp(&b.descript.to_lowercase()).then(a.descript.cmp(&b.descript)));
    for n in nodes.iter_mut() {
        sort_tree(&mut n.children);
    }
}

impl Session {
    /// FormTaskListBlock_Load and InitializeTree.
    pub fn task_blocks_open(&mut self) -> Result<TaskBlocks> {
        let user = self.user.user_num;
        let all = self.db.select::<TaskList>("", ())?;
        let by_num: HashMap<i64, &TaskList> = all.iter().map(|t| (t.task_list_num, t)).collect();
        let db = self.db.select::<UserOdPref>("WHERE UserNum = ? AND FkeyType = ? ORDER BY UserOdPrefNum", (user, UserOdFkeyType::TaskListBlock.0))?;
        let mut first: HashMap<i64, i64> = HashMap::new();
        let mut blocked: HashMap<i64, bool> = HashMap::new();
        for p in &db {
            if let std::collections::hash_map::Entry::Vacant(e) = first.entry(p.fkey) {
                e.insert(p.user_od_pref_num);
                blocked.insert(p.fkey, p.value_string == "1");
            }
        }
        // RefreshUserTrunk without the archived lists or lists under an archived list.
        let subs: Vec<TaskList> = self
            .db
            .select::<TaskList>(
                "WHERE TaskListNum IN (SELECT TaskListNum FROM tasksubscription WHERE UserNum = ? AND TaskListNum != 0) ORDER BY Descript, DateTimeEntry",
                (user,),
            )?
            .into_iter()
            .filter(|t| t.task_list_status != TaskListStatusEnum::Archived)
            .filter(|t| !anchor_archived(&by_num, t))
            .collect();
        // The leaves under each subscribed list (the list itself when it has none).
        let mut children: HashMap<i64, Vec<&TaskList>> = HashMap::new();
        for t in &all {
            children.entry(t.parent).or_default().push(t);
        }
        fn leaves<'a>(t: &'a TaskList, children: &HashMap<i64, Vec<&'a TaskList>>, out: &mut Vec<&'a TaskList>) {
            match children.get(&t.task_list_num) {
                Some(kids) if !kids.is_empty() => {
                    for k in kids {
                        leaves(k, children, out);
                    }
                }
                _ => out.push(t),
            }
        }
        let mut leaf_lists: Vec<&TaskList> = vec![];
        for t in &subs {
            leaves(t, &children, &mut leaf_lists);
        }
        // Every list from the leaves up to the top (GetAllTaskListsRecursive), each once.
        let mut chosen: Vec<i64> = vec![];
        fn up(num: i64, by_num: &HashMap<i64, &TaskList>, chosen: &mut Vec<i64>) {
            if num == 0 {
                return;
            }
            let Some(t) = by_num.get(&num) else { return };
            up(t.parent, by_num, chosen);
            if !chosen.contains(&num) {
                chosen.push(num);
            }
        }
        for t in &leaf_lists {
            up(t.task_list_num, &by_num, &mut chosen);
        }
        fn build(num: i64, by_num: &HashMap<i64, &TaskList>, chosen: &[i64], blocked: &HashMap<i64, bool>) -> BlockNode {
            let t = by_num[&num];
            let kids: Vec<BlockNode> = chosen.iter().filter(|c| by_num[*c].parent == num).map(|c| build(*c, by_num, chosen, blocked)).collect();
            BlockNode { task_list_num: num, descript: t.descript.clone(), checked: blocked.get(&num).copied().unwrap_or(false), children: kids }
        }
        let mut roots: Vec<BlockNode> = chosen.iter().filter(|c| by_num[*c].parent == 0).map(|c| build(*c, &by_num, &chosen, &blocked)).collect();
        sort_tree(&mut roots);
        Ok(TaskBlocks { roots, db, first })
    }

    /// butSave_Click: a TaskListBlock row for every list in the tree ("1" checked, "0" not), keeping the first row a
    /// list had; UserOdPrefs.Sync inserts, updates, and deletes the user's other block rows; the signal when changed.
    pub fn task_blocks_save(&mut self, b: &TaskBlocks) -> Result<()> {
        let user = self.user.user_num;
        let mut nodes: Vec<&BlockNode> = vec![];
        for r in &b.roots {
            r.walk(&mut nodes);
        }
        let mut changed = false;
        let mut kept: Vec<i64> = vec![];
        for n in nodes {
            let value = if n.checked { "1" } else { "0" };
            match b.first.get(&n.task_list_num) {
                Some(num) => {
                    kept.push(*num);
                    if let Some(old) = b.db.iter().find(|p| p.user_od_pref_num == *num) {
                        let mut new = old.clone();
                        new.value_string = value.into();
                        new.fkey = n.task_list_num;
                        new.fkey_type = UserOdFkeyType::TaskListBlock;
                        new.user_num = user;
                        new.clinic_num = 0;
                        if self.db.update(&new, old)? {
                            changed = true;
                        }
                    }
                }
                None => {
                    let mut p = UserOdPref { user_num: user, fkey: n.task_list_num, fkey_type: UserOdFkeyType::TaskListBlock, value_string: value.into(), ..Default::default() };
                    self.db.insert(&mut p)?;
                    changed = true;
                }
            }
        }
        for p in &b.db {
            if !kept.contains(&p.user_od_pref_num) {
                self.db.execute("DELETE FROM userodpref WHERE UserOdPrefNum = ?", (p.user_od_pref_num,))?;
                changed = true;
            }
        }
        if changed {
            let mut sig = Signalod { i_type: InvalidType::UserOdPrefs, f_key: user, f_key_type: "UserOd".into(), ..Default::default() };
            self.db.insert(&mut sig)?;
        }
        Ok(())
    }
}

/// TaskLists.IsAnchorTaskListArchived2.
fn anchor_archived(by_num: &HashMap<i64, &TaskList>, t: &TaskList) -> bool {
    if t.parent == 0 {
        return false;
    }
    match by_num.get(&t.parent) {
        Some(p) if p.task_list_status == TaskListStatusEnum::Archived => true,
        Some(p) => anchor_archived(by_num, p),
        None => false,
    }
}
