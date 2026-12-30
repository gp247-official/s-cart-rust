# Test vectors of the storefront unit — sources

Generated 2026-12-09 from S-Cart PHP (`vendor/gp247/shop`, commit `c293996`) with PHP 8.3.32 CLI (mbstring, PCRE2 10.42).
Paths below are relative to `vendor/gp247/shop/src/`. No database was touched; no Laravel app was booted.

| Vector file | PHP source (sha1) | How it was produced | Generator script |
|---|---|---|---|
| `storefront_search-tokenizer.json` | `Search/Tokenizer.php` (`9348aa9f0b52736b9ca8e4b733cb2c0adf2d9ae8`), `Search/ProductSearchQuery.php` (`4e66d8cae500510af2f90838eb7e757bd3364d01`) | Real classes `require`d directly and called (`normalize`, `words(normalize(x))`, `terms`, `queryTerms`, `compact`, `ProductSearchQuery::make`). 89 shared inputs + 16 SKU-like inputs for `compact`. | `gen_tokenizer.php` (+ `common.php`) |
| `storefront_search-document.json` | `Search/SearchDocument.php` (`f002f1f64fff2eb77f377bc48e0387a0bb9fc6d7`), `Search/Tokenizer.php` (as above) | Real `SearchDocument` constructed by hand (no `forProducts()`, no DB) and `postings()` called. 16 cases. | `gen_search_document.php` (+ `common.php`) |
| `storefront_effective-price.json` | `Models/ShopProduct.php` (`867b75653c43c6265728ce213f34d132c79ce51c`: `getFinalPrice`, `getRetailPrice`, `getPercentDiscount`, `processPromotionPrice`), `Library/Helpers/cart_store.php` (`b24b51008b6844e7f5b2588e7802fec3dd6da4a7`: `gp247_cart_options_price`), `Views/templates/GP247Front/common/shop_show_price.blade.php` (`d4b422eba1445bbbce403a682744d5cae71fe145`), `Views/templates/GP247Front/blocks/shop_product_promotion.blade.php` (`478cb2e31bd80eea79505a6989ba2ac278e0ba91`), `Admin/Database/Migrations/00_00_00_create_tables_shop.php` (`3b4cb1aeac8e871646e7788fbab50f64d28adf93`) | Eloquent model needs a DB, so the arithmetic and date test were copied verbatim into the script (with `date()` replaced by the case's `now`) and evaluated in PHP 8.3. 35 cases. | `gen_effective_price.php` (+ `common.php`); `search_round.php`, `search_round2.php` (search for `round()` divergences) |

Generator scripts were kept outside the repository (session scratchpad `scratchpad/vectors/`); regenerate by re-running them
against the same PHP sources and PHP 8.3 — the percent-discount quirk cases depend on PHP 8.3 `round()`.
