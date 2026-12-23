//! The tables of the practice database, generated from the C# data layer (tools/gen_model.py).
pub mod table;
pub mod generated {
    pub mod enums;
    pub mod tables;
}
pub use generated::{enums::*, tables::*};
