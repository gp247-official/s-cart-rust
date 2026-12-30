//! Pure rules of the storefront: prices, the cart and the wish and comparison lists, listing options, the search
//! tokenizer and ranking, HTML output. No I/O (architecture guard of gp247-core).

pub mod cart;
pub mod checkout;
pub mod effective_price;
pub mod listing;
pub mod product_list;
pub mod quote;
pub mod search;
