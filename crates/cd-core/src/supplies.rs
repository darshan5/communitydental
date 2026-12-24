//! Manage > Supply Inventory: the supplies-needed list (FormSupplyInventory, FrmSupplyNeededEdit), suppliers
//! (FormSuppliers, FormSupplierEdit), supplies (FormSupplies, FormSupplyEdit), orders (FormSupplyOrders,
//! FormSupplyOrderEdit, FormSupplyOrderItemEdit) and equipment (FormEquipment, FormEquipmentEdit).
use crate::{fail, security_log, Result, Session};
use cd_model::*;
use chrono::NaiveDate;

/// The date 24.3 gives an order not placed yet ("pending").
pub fn pending_date() -> NaiveDate {
    NaiveDate::from_ymd_opt(2300, 1, 1).unwrap()
}

/// ToString("n"): two decimals with thousands separators.
pub fn n2(x: f64) -> String {
    let s = format!("{:.2}", cd_db::dotnet_round(x, 2));
    let (int, frac) = s.split_once('.').unwrap_or((&s, "00"));
    let (neg, digits) = int.strip_prefix('-').map_or(("", int), |d| ("-", d));
    let mut g = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            g.push(',');
        }
        g.push(c);
    }
    format!("{neg}{g}.{frac}")
}

/// float.ToString().
fn f32s(x: f32) -> String {
    format!("{x}")
}

/// The supplies grid's filter.
#[derive(Clone, Debug, Default)]
pub struct SupplyFilter {
    /// None for all suppliers.
    pub suppliers: Option<Vec<i64>>,
    pub categories: Option<Vec<i64>>,
    pub show_hidden: bool,
    pub find: String,
}

/// FormSupplyEdit's boxes.
#[derive(Clone, Debug, Default)]
pub struct SupplyFields {
    pub category: i64,
    pub catalog_number: String,
    pub descript: String,
    pub level_desired: String,
    pub order_qty: String,
    pub price: String,
    pub on_hand: String,
    pub hidden: bool,
}

/// FormSupplyOrderEdit's boxes.
#[derive(Clone, Debug, Default)]
pub struct OrderFields {
    pub date_placed: String,
    pub amount_total: String,
    pub shipping: String,
    pub date_received: String,
    pub note: String,
    pub user_num: i64,
}

/// FormEquipmentEdit's boxes.
#[derive(Clone, Debug, Default)]
pub struct EquipmentFields {
    pub description: String,
    pub serial_number: String,
    pub model_year: String,
    pub date_purchased: String,
    pub date_sold: String,
    pub purchase_cost: String,
    pub market_value: String,
    pub location: String,
    pub status: String,
}

fn date_box(t: &str) -> Result<NaiveDate> {
    if t.trim().is_empty() {
        return Ok(cd_model::table::MIN_DATE);
    }
    crate::format::parse_short_date(t).ok_or_else(|| crate::Error("Please fix data entry errors first.".into()))
}

fn num_box(t: &str) -> Result<f64> {
    if t.trim().is_empty() {
        return Ok(0.0);
    }
    t.trim().replace(',', "").parse::<f64>().map_err(|_| crate::Error("Please fix data entry errors first.".into()))
}

impl Session {
    // ---- Supplies needed ----

    pub fn supplies_needed(&mut self) -> Result<Vec<SupplyNeeded>> {
        Ok(self.db.select::<SupplyNeeded>("ORDER BY DateAdded", ())?)
    }

    /// FrmSupplyNeededEdit Save.
    pub fn supply_needed_save(&mut self, n: &mut SupplyNeeded, date: &str, description: &str) -> Result<()> {
        let d = crate::format::parse_short_date(date).ok_or_else(|| crate::Error("Please fix data entry errors first.".into()))?;
        let old = n.clone();
        n.date_added = d;
        n.description = description.into();
        if n.supply_needed_num == 0 {
            self.db.insert(n)?;
        } else {
            self.db.update(n, &old)?;
        }
        Ok(())
    }

    pub fn supply_needed_delete(&mut self, n: &SupplyNeeded) -> Result<()> {
        self.db.execute("DELETE FROM supplyneeded WHERE SupplyNeededNum = ?", (n.supply_needed_num,))?;
        Ok(())
    }

    // ---- Suppliers ----

    pub fn suppliers(&mut self) -> Result<Vec<Supplier>> {
        Ok(self.db.select::<Supplier>("ORDER BY Name", ())?)
    }

    pub fn suppliers_open(&mut self) -> Result<Vec<Supplier>> {
        self.require(EnumPermType::SupplierEdit)?;
        self.suppliers()
    }

    pub fn supplier_save(&mut self, s: &mut Supplier, new: &Supplier) -> Result<()> {
        if new.name.is_empty() {
            return fail("Please enter a name.");
        }
        let old = s.clone();
        *s = Supplier { supplier_num: old.supplier_num, ..new.clone() };
        if s.supplier_num == 0 {
            self.db.insert(s)?;
        } else {
            self.db.update(s, &old)?;
        }
        Ok(())
    }

    /// Delete after "Delete?" (Suppliers.DeleteObject: not while on an order or a supply).
    pub fn supplier_delete(&mut self, s: &Supplier) -> Result<()> {
        let n = s.supplier_num;
        if self.count("SELECT COUNT(*) FROM supplyorder WHERE SupplierNum = ?", n)? > 0 {
            return fail("Supplier is already in use on an order. Not allowed to delete.");
        }
        if self.count("SELECT COUNT(*) FROM supply WHERE SupplierNum = ?", n)? > 0 {
            return fail("Supplier is already in use on a supply. Not allowed to delete.");
        }
        self.db.execute("DELETE FROM supplier WHERE SupplierNum = ?", (n,))?;
        Ok(())
    }

    fn count(&mut self, sql: &str, n: i64) -> Result<i64> {
        Ok(self.db.rows(sql, (n,))?.first().map_or(0, |r| r[0].as_i64()))
    }

    // ---- Supplies ----

    /// The supply categories (not hidden), in order.
    pub fn supply_categories(&mut self) -> Result<Vec<Def>> {
        Ok(self.db.select::<Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder", (DefCat::SupplyCats.0,))?)
    }

    fn supply_query(&mut self, f: &SupplyFilter) -> Result<Vec<Supply>> {
        let mut sql = String::from("SELECT supply.SupplyNum FROM supply,definition WHERE definition.DefNum=supply.Category ");
        if let Some(s) = &f.suppliers {
            let list = if s.is_empty() { "0".to_string() } else { s.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",") };
            sql += &format!("AND SupplierNum IN ({list}) ");
        }
        if !f.show_hidden {
            sql += "AND supply.IsHidden=0 ";
        }
        let find = f.find.replace('\\', "\\\\").replace('\'', "\\'");
        if !f.find.is_empty() {
            sql += &format!("AND (supply.Descript LIKE '%{find}%' OR supply.CatalogNumber LIKE '%{find}%' )");
        }
        if let Some(c) = &f.categories {
            if !c.is_empty() {
                sql += &format!("AND supply.Category IN ({}) ", c.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(","));
            }
        }
        sql += "ORDER BY definition.ItemOrder,supply.ItemOrder";
        let nums: Vec<i64> = self.db.rows(&sql, ())?.iter().map(|r| r[0].as_i64()).collect();
        let mut out = vec![];
        for n in nums {
            if let Some(s) = self.db.select_one::<Supply>(n)? {
                out.push(s);
            }
        }
        Ok(out)
    }

    /// FormSupplies.FillGrid: the supplies, with duplicate orders in a category renumbered first (all suppliers, no
    /// search), and the grid's cells.
    pub fn supplies_list(&mut self, f: &SupplyFilter) -> Result<(Vec<Supply>, Vec<Vec<String>>)> {
        let mut list = self.supply_query(f)?;
        if f.find.is_empty() && f.suppliers.is_none() {
            let mut fixed = false;
            let mut i = 1;
            while i < list.len() {
                if list[i].category == list[i - 1].category && list[i].item_order == list[i - 1].item_order {
                    fixed = true;
                    let cat = list[i].category;
                    // FixItemOrders.
                    let all = self.supply_query(&SupplyFilter { suppliers: None, categories: Some(vec![cat]), show_hidden: true, find: String::new() })?;
                    for (k, s) in all.into_iter().enumerate() {
                        if s.item_order != k as i32 {
                            let mut n = s.clone();
                            n.item_order = k as i32;
                            self.db.update(&n, &s)?;
                        }
                    }
                    while i < list.len() && list[i].category == list[i - 1].category {
                        i += 1;
                    }
                }
                i += 1;
            }
            if fixed {
                list = self.supply_query(f)?;
            }
        }
        let cats: std::collections::HashMap<i64, String> = self.db.select::<Def>("WHERE Category = ?", (DefCat::SupplyCats.0,))?.into_iter().map(|d| (d.def_num, d.item_name)).collect();
        let suppliers = self.suppliers()?;
        let name = |n: i64| suppliers.iter().find(|s| s.supplier_num == n).map(|s| s.name.clone()).unwrap_or_default();
        let mut rows = vec![];
        for (i, s) in list.iter().enumerate() {
            rows.push(vec![
                if i == 0 || s.category != list[i - 1].category { cats.get(&s.category).cloned().unwrap_or_default() } else { String::new() },
                s.catalog_number.clone(),
                name(s.supplier_num),
                s.descript.clone(),
                if s.price == 0.0 { String::new() } else { n2(s.price) },
                if s.level_desired == 0.0 { String::new() } else { f32s(s.level_desired) },
                f32s(s.level_on_hand),
                if s.order_qty == 0 { String::new() } else { s.order_qty.to_string() },
                if s.is_hidden { "X".into() } else { String::new() },
            ]);
        }
        Ok((list, rows))
    }

    /// Add in the supplies window: one supplier must be chosen; the category and place come from the row selected.
    pub fn supply_new(&mut self, supplier: Option<i64>, selected: Option<&Supply>, category_filter: Option<i64>) -> Result<(Supply, SupplyFields)> {
        let cats = self.supply_categories()?;
        if cats.is_empty() {
            return fail("No supply categories have been created.  Go to the supply inventory window, select categories, and enter at least one supply category first.");
        }
        if self.suppliers()?.is_empty() {
            return fail("No suppliers have been created.  Go to the suppliers window to add suppliers first.");
        }
        let Some(supplier) = supplier else { return fail("Please select one supplier, first.") };
        let category = selected.map(|s| s.category).or(category_filter).unwrap_or(cats[0].def_num);
        let item_order = match selected {
            Some(s) => s.item_order,
            None => self.db.rows("SELECT MAX(ItemOrder) FROM supply WHERE Category = ?", (category,))?.first().map_or(-1, |r| if r[0].as_str().is_empty() { -1 } else { r[0].as_i64() as i32 }) + 1,
        };
        let s = Supply { supplier_num: supplier, category, item_order, ..Default::default() };
        let f = self.supply_fields(&s);
        Ok((s, f))
    }

    pub fn supply_fields(&mut self, s: &Supply) -> SupplyFields {
        SupplyFields {
            category: s.category,
            catalog_number: s.catalog_number.clone(),
            descript: s.descript.clone(),
            level_desired: if s.level_desired != 0.0 { f32s(s.level_desired) } else { String::new() },
            order_qty: if s.order_qty != 0 { s.order_qty.to_string() } else { String::new() },
            price: if s.price != 0.0 { n2(s.price) } else { String::new() },
            on_hand: if s.level_on_hand != 0.0 { f32s(s.level_on_hand) } else { String::new() },
            hidden: s.is_hidden,
        }
    }

    /// FormSupplyEdit Save; a new supply then pushes the others in its category down (OrderAddOneGreater).
    pub fn supply_save(&mut self, s: &mut Supply, f: &SupplyFields) -> Result<()> {
        let level = num_box(&f.level_desired)?;
        let price = num_box(&f.price)?;
        let qty = num_box(&f.order_qty)?;
        if f.descript.is_empty() {
            return fail("Please enter a description.");
        }
        let old = s.clone();
        s.category = f.category;
        s.catalog_number = f.catalog_number.clone();
        s.descript = f.descript.clone();
        s.level_desired = level as f32;
        s.order_qty = qty as i32;
        s.price = price;
        s.level_on_hand = f.on_hand.trim().parse::<f32>().unwrap_or(0.0);
        if s.is_hidden != f.hidden {
            s.item_order = 0;
        }
        s.is_hidden = f.hidden;
        if s.supply_num == 0 {
            let order = old.item_order;
            self.db.insert(s)?;
            self.db.execute("UPDATE supply SET ItemOrder=(ItemOrder+1) WHERE ItemOrder >= ? AND Category = ? AND SupplyNum != ?", (order, s.category, s.supply_num))?;
        } else {
            self.db.update(s, &old)?;
        }
        Ok(())
    }

    /// Delete after "Delete?" (Supplies.DeleteObject).
    pub fn supply_delete(&mut self, s: &Supply) -> Result<()> {
        if self.count("SELECT COUNT(*) FROM supplyorderitem WHERE SupplyNum = ?", s.supply_num)? > 0 {
            return fail("Supply is already in use on an order. Not allowed to delete.");
        }
        self.db.execute("DELETE FROM supply WHERE SupplyNum = ?", (s.supply_num,))?;
        self.db.execute("UPDATE supply SET ItemOrder=(ItemOrder-1) WHERE Category = ? AND ItemOrder > ?", (s.category, s.item_order))?;
        Ok(())
    }

    /// Up and Down: the selected run of supplies moves past its neighbor in the category.
    pub fn supply_move(&mut self, f: &SupplyFilter, list: &[Supply], selected: &[usize], up: bool) -> Result<()> {
        if !f.find.is_empty() {
            return fail("Not allowed unless search text is empty.");
        }
        if f.suppliers.is_some() {
            return fail("Not allowed unless All suppliers are selected.");
        }
        let mut sel = selected.to_vec();
        sel.sort();
        if sel.is_empty() {
            return fail("Please select at least one supply, first.");
        }
        for i in 1..sel.len() {
            if list[sel[0]].category != list[sel[i]].category {
                return fail("All selected supplies must be in the same category.");
            }
            if sel[i - 1] + 1 != sel[i] {
                return fail("Selection must not have gaps.");
            }
        }
        let nums = sel.iter().map(|i| list[*i].supply_num.to_string()).collect::<Vec<_>>().join(",");
        let count = sel.len() as i32;
        if up {
            if sel[0] == 0 {
                return Ok(());
            }
            let above = &list[sel[0] - 1];
            if list[sel[0]].category != above.category {
                return fail("Already at top of category.");
            }
            let mv = list[sel[0]].item_order - above.item_order;
            self.db.execute(&format!("UPDATE supply SET ItemOrder=(ItemOrder-{mv}) WHERE SupplyNum IN({nums})"), ())?;
            let mut n = above.clone();
            n.item_order += count + mv - 1;
            self.db.update(&n, above)?;
        } else {
            let last = *sel.last().unwrap();
            if last == list.len() - 1 {
                return Ok(());
            }
            let below = &list[last + 1];
            if list[last].category != below.category {
                return fail("Already at bottom of category.");
            }
            let mv = below.item_order - list[last].item_order;
            self.db.execute(&format!("UPDATE supply SET ItemOrder=(ItemOrder+{mv}) WHERE SupplyNum IN({nums})"), ())?;
            let mut n = below.clone();
            n.item_order -= count + mv - 1;
            self.db.update(&n, below)?;
        }
        Ok(())
    }

    /// Enter Qty: the On Hand or Order cell typed (gridMain_CellLeave).
    pub fn supply_set_counts(&mut self, s: &Supply, on_hand: &str, order: &str) -> Result<()> {
        let mut n = s.clone();
        n.order_qty = order.trim().parse::<i32>().unwrap_or(0);
        n.level_on_hand = on_hand.trim().parse::<f32>().unwrap_or(0.0);
        self.db.update(&n, s)?;
        Ok(())
    }

    /// Create Orders from the supplies selected, or (`by_qty`) from every supply with an order quantity (which is
    /// then cleared). Ok(count of orders made): "Done. Added {n} orders.  Manage orders from Orders window".
    pub fn supply_create_orders(&mut self, supplies: &[Supply], by_qty: bool) -> Result<usize> {
        if !by_qty && supplies.is_empty() {
            return fail("Please select supplies, first.");
        }
        let user = self.user.clone();
        let mut orders: Vec<SupplyOrder> = vec![];
        for s in supplies {
            if by_qty && s.order_qty == 0 {
                continue;
            }
            let idx = match orders.iter().position(|o| o.supplier_num == s.supplier_num) {
                Some(i) => i,
                None => {
                    let mut o = SupplyOrder { supplier_num: s.supplier_num, date_placed: NaiveDate::from_ymd_opt(2500, 1, 1).unwrap(), user_num: user.user_num, ..Default::default() };
                    security_log::write(&mut self.db, &user, EnumPermType::SupplyPurchases, 0, "New Order Added.", 0)?;
                    self.db.insert(&mut o)?;
                    orders.push(o);
                    orders.len() - 1
                }
            };
            let mut item = SupplyOrderItem { supply_num: s.supply_num, qty: s.order_qty, price: s.price, supply_order_num: orders[idx].supply_order_num, ..Default::default() };
            self.db.insert(&mut item)?;
            if by_qty {
                let mut n = s.clone();
                n.order_qty = 0;
                self.db.update(&n, s)?;
            }
        }
        if by_qty && orders.is_empty() {
            return fail("Please enter quantities for supplies first.");
        }
        for o in &orders {
            self.supply_order_update_price(o.supply_order_num)?;
        }
        Ok(orders.len())
    }

    // ---- Orders ----

    /// FormSupplyOrders.FillGridOrders: received orders last unless shown, by date placed; with the grid's cells.
    pub fn supply_orders(&mut self, supplier: i64, show_received: bool) -> Result<Vec<(SupplyOrder, Vec<String>)>> {
        let mut list = if supplier > 0 { self.db.select::<SupplyOrder>("WHERE SupplierNum = ? ORDER BY DatePlaced", (supplier,))? } else { self.db.select::<SupplyOrder>("ORDER BY DatePlaced", ())? };
        if !show_received {
            list.retain(|o| chrono::Datelike::year(&o.date_received) < 1880);
        }
        // OrderBy(not received).ThenBy(DatePlaced), stable.
        list.sort_by(|a, b| (chrono::Datelike::year(&a.date_received) < 1880).cmp(&(chrono::Datelike::year(&b.date_received) < 1880)).then(a.date_placed.cmp(&b.date_placed)));
        let suppliers = self.suppliers()?;
        let mut out = vec![];
        for o in list {
            let pending = chrono::Datelike::year(&o.date_placed) > 2200;
            let user = if pending || o.user_num == 0 { String::new() } else { self.db.select_one::<Userod>(o.user_num)?.map(|u| u.user_name).unwrap_or_default() };
            let cells = vec![
                if pending { "pending".into() } else { crate::format::short_date_raw(o.date_placed) },
                if chrono::Datelike::year(&o.date_received) < 1880 { String::new() } else { crate::format::short_date_raw(o.date_received) },
                crate::format::currency(o.amount_total),
                crate::format::currency(o.shipping_charge),
                suppliers.iter().find(|s| s.supplier_num == o.supplier_num).map(|s| s.name.clone()).unwrap_or_default(),
                o.note.clone(),
                user,
            ];
            out.push((o, cells));
        }
        Ok(out)
    }

    /// The order's items (SupplyOrderItems.GetItemsInfoForOrder) with their cells: catalog number, description,
    /// quantity, price, subtotal, date received.
    pub fn supply_order_items(&mut self, order: i64) -> Result<Vec<(SupplyOrderItem, Vec<String>)>> {
        let nums: Vec<i64> = self
            .db
            .rows(
                "SELECT SupplyOrderItemNum FROM supplyorderitem,definition,supply WHERE definition.DefNum=supply.Category AND supply.SupplyNum=supplyorderitem.SupplyNum AND supplyorderitem.SupplyOrderNum = ? ORDER BY definition.ItemOrder,supply.ItemOrder",
                (order,),
            )?
            .iter()
            .map(|r| r[0].as_i64())
            .collect();
        let mut out = vec![];
        for n in nums {
            let Some(it) = self.db.select_one::<SupplyOrderItem>(n)? else { continue };
            let s = self.db.select_one::<Supply>(it.supply_num)?.unwrap_or_default();
            let cells = vec![
                s.catalog_number,
                s.descript,
                it.qty.to_string(),
                n2(it.price),
                n2(it.qty as f64 * it.price),
                if chrono::Datelike::year(&it.date_received) < 1880 { "pending".into() } else { crate::format::short_date_raw(it.date_received) },
            ];
            out.push((it, cells));
        }
        Ok(out)
    }

    /// New Order: for the supplier chosen, unless one is already pending.
    pub fn supply_order_new(&mut self, supplier: Option<i64>, orders: &[SupplyOrder]) -> Result<SupplyOrder> {
        let Some(supplier) = supplier else { return fail("Please select a supplier first.") };
        if orders.iter().any(|o| chrono::Datelike::year(&o.date_placed) > 2200) {
            return fail("Not allowed to add a new order when there is already one pending.  Please finish the other order instead.");
        }
        let user = self.user.clone();
        security_log::write(&mut self.db, &user, EnumPermType::SupplyPurchases, 0, "New Order Added.", 0)?;
        let mut o = SupplyOrder { supplier_num: supplier, date_placed: pending_date(), ..Default::default() };
        self.db.insert(&mut o)?;
        Ok(o)
    }

    /// Add Supply: the supplies picked go on the order (one each, at their price) unless already on it.
    pub fn supply_order_add(&mut self, order: &SupplyOrder, picked: &[Supply]) -> Result<()> {
        let existing: Vec<i64> = self.db.select::<SupplyOrderItem>("WHERE SupplyOrderNum = ?", (order.supply_order_num,))?.into_iter().map(|i| i.supply_num).collect();
        for s in picked {
            if existing.contains(&s.supply_num) {
                continue;
            }
            let mut it = SupplyOrderItem { supply_num: s.supply_num, qty: 1, price: s.price, supply_order_num: order.supply_order_num, ..Default::default() };
            self.db.insert(&mut it)?;
        }
        self.supply_order_update_price(order.supply_order_num)?;
        Ok(())
    }

    /// SupplyOrders.UpdateOrderPrice: the order's total from its items.
    pub fn supply_order_update_price(&mut self, order: i64) -> Result<()> {
        let total = self.db.rows("SELECT SUM(Qty*Price) FROM supplyorderitem WHERE SupplyOrderNum = ?", (order,))?.first().map_or(0.0, |r| r[0].as_f64());
        if let Some(o) = self.db.select_one::<SupplyOrder>(order)? {
            let mut n = o.clone();
            n.amount_total = total;
            self.db.update(&n, &o)?;
        }
        Ok(())
    }

    /// The order window's boxes (a pending order shows today and the user).
    pub fn supply_order_fields(&mut self, o: &mut SupplyOrder) -> OrderFields {
        let pending = chrono::Datelike::year(&o.date_placed) > 2200;
        if pending {
            o.user_num = self.user.user_num;
        }
        OrderFields {
            date_placed: if pending { crate::format::short_date_raw(self.today()) } else { crate::format::short_date_raw(o.date_placed) },
            amount_total: n2(o.amount_total),
            shipping: n2(o.shipping_charge),
            date_received: if chrono::Datelike::year(&o.date_received) > 1880 { crate::format::short_date_raw(o.date_received) } else { String::new() },
            note: o.note.clone(),
            user_num: o.user_num,
        }
    }

    /// FormSupplyOrderEdit Save. Ok(Some(question)) asks "There are some items not marked as received with this
    /// order. Mark them received?"; call again with the answer in `mark_items`.
    pub fn supply_order_save(&mut self, o: &mut SupplyOrder, f: &OrderFields, mark_items: Option<bool>) -> Result<Option<String>> {
        let old = self.db.select_one::<SupplyOrder>(o.supply_order_num)?.unwrap_or_default();
        let placed = date_box(&f.date_placed)?;
        let amount = num_box(&f.amount_total)?;
        let shipping = num_box(&f.shipping)?;
        let received = date_box(&f.date_received)?;
        if chrono::Datelike::year(&old.date_received) < 1880 && !f.date_received.is_empty() && mark_items.is_none() {
            let items = self.db.select::<SupplyOrderItem>("WHERE SupplyOrderNum = ?", (o.supply_order_num,))?;
            if items.iter().any(|i| chrono::Datelike::year(&i.date_received) < 1880) {
                return Ok(Some("There are some items not marked as received with this order. Mark them received?".into()));
            }
        }
        if f.date_placed.is_empty() {
            o.date_placed = pending_date();
            o.user_num = 0;
        } else {
            o.date_placed = placed;
            o.user_num = f.user_num;
        }
        o.amount_total = amount;
        o.note = f.note.clone();
        o.shipping_charge = shipping;
        o.date_received = received;
        let was_pending = chrono::Datelike::year(&old.date_placed) > 2200;
        let is_pending = chrono::Datelike::year(&o.date_placed) > 2200;
        let user = self.user.clone();
        if was_pending && !is_pending {
            let name = self.db.select_one::<Supplier>(o.supplier_num)?.map(|s| s.name).unwrap_or_default();
            // C#'s default double ToString for the amounts.
            let g = |x: f64| if x.fract() == 0.0 { format!("{}", x as i64) } else { format!("{x}") };
            security_log::write(
                &mut self.db,
                &user,
                EnumPermType::SupplyPurchases,
                0,
                &format!("Order Placed - Date Placed: {}, Amount: ${}, Shipping: ${}, Supplier: {name}", crate::format::short_date_raw(o.date_placed), g(o.amount_total), g(o.shipping_charge)),
                0,
            )?;
        }
        if mark_items == Some(true) {
            for it in self.db.select::<SupplyOrderItem>("WHERE SupplyOrderNum = ?", (o.supply_order_num,))? {
                if chrono::Datelike::year(&it.date_received) < 1880 {
                    let mut n = it.clone();
                    n.date_received = received;
                    self.db.update(&n, &it)?;
                }
            }
        }
        let n = o.clone();
        self.db.update(&n, &old)?;
        Ok(None)
    }

    /// Delete after "Delete entire order?".
    pub fn supply_order_delete(&mut self, o: &SupplyOrder) -> Result<()> {
        let name = self.db.select_one::<Supplier>(o.supplier_num)?.map(|s| s.name).unwrap_or_default();
        let user = self.user.clone();
        security_log::write(&mut self.db, &user, EnumPermType::SupplyPurchases, 0, &format!("Order Deleted - Supplier: {name}"), 0)?;
        self.db.execute("DELETE FROM supplyorderitem WHERE SupplyOrderNum = ?", (o.supply_order_num,))?;
        self.db.execute("DELETE FROM supplyorder WHERE SupplyOrderNum = ?", (o.supply_order_num,))?;
        Ok(())
    }

    /// FormSupplyOrderItemEdit Save (or the grid's Qty and Price cells), then the order's total.
    pub fn supply_order_item_save(&mut self, it: &SupplyOrderItem, qty: &str, price: &str, received: &str) -> Result<()> {
        let q: i32 = if qty.trim().is_empty() { 0 } else { qty.trim().parse().map_err(|_| crate::Error("Please fix data entry errors first.".into()))? };
        let p = num_box(price)?;
        let mut n = it.clone();
        n.qty = q;
        n.price = p;
        n.date_received = date_box(received)?;
        self.db.update(&n, it)?;
        self.supply_order_update_price(it.supply_order_num)
    }

    pub fn supply_order_item_delete(&mut self, it: &SupplyOrderItem) -> Result<()> {
        self.db.execute("DELETE FROM supplyorderitem WHERE SupplyOrderItemNum = ?", (it.supply_order_item_num,))?;
        self.supply_order_update_price(it.supply_order_num)
    }

    /// The "show received orders" box, remembered per user (UserOdPrefs, ReceivedSupplyOrders).
    pub fn supply_show_received(&mut self) -> Result<bool> {
        let p = self.db.select::<UserOdPref>("WHERE UserNum = ? AND FkeyType = ?", (self.user.user_num, UserOdFkeyType::ReceivedSupplyOrders.0))?;
        Ok(p.first().is_some_and(|x| x.value_string == "1"))
    }

    pub fn supply_set_show_received(&mut self, on: bool) -> Result<()> {
        let p = self.db.select::<UserOdPref>("WHERE UserNum = ? AND FkeyType = ?", (self.user.user_num, UserOdFkeyType::ReceivedSupplyOrders.0))?;
        let v = if on { "1" } else { "0" };
        match p.into_iter().next() {
            Some(old) => {
                let mut n = old.clone();
                n.value_string = v.into();
                self.db.update(&n, &old)?;
            }
            None => {
                let mut n = UserOdPref { user_num: self.user.user_num, fkey_type: UserOdFkeyType::ReceivedSupplyOrders, value_string: v.into(), ..Default::default() };
                self.db.insert(&mut n)?;
            }
        }
        Ok(())
    }

    // ---- Equipment ----

    /// FormEquipment.FillGrid: 0 purchased, 1 sold, 2 all, in the date range, matching the serial, description or
    /// location typed.
    pub fn equipment_list(&mut self, mode: u8, from: &str, to: &str, find: &str) -> Result<(Vec<Equipment>, Vec<Vec<String>>)> {
        self.require(EnumPermType::EquipmentSetup)?;
        let from = if from.trim().is_empty() { NaiveDate::from_ymd_opt(1, 1, 2).unwrap() } else { crate::format::parse_short_date(from).ok_or_else(|| crate::Error("Invalid date.".into()))? };
        let to = if to.trim().is_empty() { NaiveDate::from_ymd_opt(9999, 12, 31).unwrap() } else { crate::format::parse_short_date(to).ok_or_else(|| crate::Error("Invalid date.".into()))? };
        let (f, t) = (from.format("%Y-%m-%d").to_string(), to.format("%Y-%m-%d").to_string());
        let like = format!("%{}%", find);
        let matching = "(SerialNumber LIKE ? OR Description LIKE ? OR Location LIKE ?)";
        let list = match mode {
            0 => self.db.select::<Equipment>(&format!("WHERE DatePurchased >= ? AND DatePurchased <= ? AND {matching} ORDER BY DatePurchased"), (f, t, like.clone(), like.clone(), like))?,
            1 => self.db.select::<Equipment>(&format!("WHERE DateSold >= ? AND DateSold <= ? AND {matching} ORDER BY DatePurchased"), (f, t, like.clone(), like.clone(), like))?,
            _ => self.db.select::<Equipment>(
                &format!("WHERE ((DatePurchased >= ? AND DatePurchased <= ?) OR (DateSold >= ? AND DateSold <= ?)) AND {matching} ORDER BY DatePurchased"),
                (f.clone(), t.clone(), f, t, like.clone(), like.clone(), like),
            )?,
        };
        let rows = list
            .iter()
            .map(|e| {
                let mut r = vec![e.description.clone(), e.serial_number.clone(), e.model_year.clone(), crate::format::short_date_raw(e.date_purchased)];
                if mode != 0 {
                    r.push(if chrono::Datelike::year(&e.date_sold) < 1880 { String::new() } else { crate::format::short_date_raw(e.date_sold) });
                }
                r.push(format!("{:.2}", e.purchase_cost));
                r.push(format!("{:.2}", e.market_value));
                if mode != 0 {
                    r.push(e.location.clone());
                }
                r.push(e.status.clone());
                r
            })
            .collect();
        Ok((list, rows))
    }

    /// Equipments.GenerateSerialNum: four characters (1-9, A-Y), not already used.
    pub fn equipment_serial(&mut self) -> Result<String> {
        use std::hash::{BuildHasher, Hasher};
        // Random numbers from the standard library's randomly seeded hasher.
        let seed = std::collections::hash_map::RandomState::new();
        let mut n: u64 = 0;
        loop {
            let s: String = (0..4)
                .map(|_| {
                    let mut h = seed.build_hasher();
                    h.write_u64(n);
                    n += 1;
                    let r = (h.finish() % 34) as u8;
                    if r < 9 {
                        (b'1' + r) as char
                    } else {
                        (b'A' + r - 9) as char
                    }
                })
                .collect();
            if self.count_s("SELECT COUNT(*) FROM equipment WHERE SerialNumber = ?", &s)? == 0 {
                return Ok(s);
            }
        }
    }

    fn count_s(&mut self, sql: &str, s: &str) -> Result<i64> {
        Ok(self.db.rows(sql, (s.to_string(),))?.first().map_or(0, |r| r[0].as_i64()))
    }

    pub fn equipment_new(&mut self) -> Result<Equipment> {
        let today = self.today();
        Ok(Equipment { serial_number: self.equipment_serial()?, date_entry: today, date_purchased: today, ..Default::default() })
    }

    pub fn equipment_fields(&self, e: &Equipment) -> EquipmentFields {
        EquipmentFields {
            description: e.description.clone(),
            serial_number: e.serial_number.clone(),
            model_year: e.model_year.clone(),
            date_purchased: if chrono::Datelike::year(&e.date_purchased) > 1880 { crate::format::short_date_raw(e.date_purchased) } else { String::new() },
            date_sold: if chrono::Datelike::year(&e.date_sold) > 1880 { crate::format::short_date_raw(e.date_sold) } else { String::new() },
            purchase_cost: if e.purchase_cost > 0.0 { format!("{:.2}", e.purchase_cost) } else { String::new() },
            market_value: if e.market_value > 0.0 { format!("{:.2}", e.market_value) } else { String::new() },
            location: e.location.clone(),
            status: e.status.clone(),
        }
    }

    /// FormEquipmentEdit Save. Ok(Some(question)) for "Date is in the future.  Continue anyway?" (OK calls again with
    /// `future_ok`).
    pub fn equipment_save(&mut self, e: &mut Equipment, f: &EquipmentFields, future_ok: bool) -> Result<Option<String>> {
        let purchased = date_box(&f.date_purchased)?;
        let sold = date_box(&f.date_sold)?;
        let cost = num_box(&f.purchase_cost)?;
        let value = num_box(&f.market_value)?;
        if f.description.is_empty() {
            return fail("Please enter a description.");
        }
        if f.date_purchased.is_empty() {
            return fail("Please enter date purchased.");
        }
        if purchased > self.today() && !future_ok {
            return Ok(Some("Date is in the future.  Continue anyway?".into()));
        }
        let old = e.clone();
        e.description = f.description.clone();
        e.serial_number = f.serial_number.clone();
        e.model_year = f.model_year.clone();
        e.date_purchased = purchased;
        e.date_sold = sold;
        e.purchase_cost = cost;
        e.market_value = value;
        e.location = f.location.clone();
        e.status = f.status.clone();
        if !f.serial_number.is_empty() && self.db.rows("SELECT COUNT(*) FROM equipment WHERE SerialNumber = ? AND EquipmentNum != ?", (e.serial_number.clone(), e.equipment_num))?.first().is_some_and(|r| r[0].as_i64() > 0) {
            return fail("Serial number already in use.  Please enter another.");
        }
        if e.equipment_num == 0 {
            self.db.insert(e)?;
        } else {
            self.db.update(e, &old)?;
        }
        Ok(None)
    }

    /// Delete after "Delete?" (EquipmentDelete for its entry date).
    pub fn equipment_delete(&mut self, e: &Equipment) -> Result<()> {
        self.require_dated(EnumPermType::EquipmentDelete, e.date_entry, 0, -1.0)?;
        self.db.execute("DELETE FROM equipment WHERE EquipmentNum = ?", (e.equipment_num,))?;
        Ok(())
    }
}

