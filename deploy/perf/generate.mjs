// Writes the catalog and the orders of a made-up shop as CSV files, for load tests.
//
//   node deploy/perf/generate.mjs --products 10000 --orders 100000 --lines 3 --out test-results/perf-data
//
// The same arguments always give the same files, so that two sites, or two versions of one, are measured on the same data.
// It only writes files: `load.sh` puts them into the database of a test site.
import { createWriteStream, mkdirSync } from 'node:fs';
import { join } from 'node:path';
import { once } from 'node:events';
import { parseArgs } from 'node:util';

const { values } = parseArgs({
    options: {
        products: { type: 'string', default: '10000' },
        orders: { type: 'string', default: '100000' },
        lines: { type: 'string', default: '3' },
        languages: { type: 'string', default: 'en' },
        out: { type: 'string', default: 'test-results/perf-data' },
    },
});
const whole = (name) => {
    const number = Number(values[name]);
    if (!Number.isInteger(number) || number < 1) {
        throw new Error(`--${name} must be a whole number above 0`);
    }
    return number;
};
const [products, orders, lines] = [whole('products'), whole('orders'), whole('lines')];
const languages = values.languages.split(',');
const CATEGORIES = 10;
const CUSTOMERS = 1000;

// A fixed seed (mulberry32): random enough for prices and words, and the same on every run.
let state = 247;
const random = () => {
    state = (state + 0x6d2b79f5) | 0;
    let t = Math.imul(state ^ (state >>> 15), 1 | state);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
};
const pick = (list) => list[Math.floor(random() * list.length)];
const id = (prefix, number) => `${prefix}-perf-${String(number).padStart(8, '0')}`;

const COLORS = ['Red', 'Blue', 'Green', 'Black', 'White', 'Grey', 'Yellow', 'Brown', 'Purple', 'Orange'];
const MATERIALS = ['cotton', 'linen', 'leather', 'steel', 'ceramic', 'bamboo', 'glass', 'wool', 'silk', 'oak'];
const THINGS = [
    'shirt',
    'mug',
    'lamp',
    'chair',
    'bag',
    'jacket',
    'bowl',
    'blanket',
    'wallet',
    'notebook',
    'clock',
    'vase',
];
const SENTENCES = [
    'Made for everyday use and easy to clean.',
    'A quiet design that fits any room.',
    'Checked by hand before it leaves the workshop.',
    'Light enough to carry the whole day.',
    'Comes in a box that is ready to give away.',
    'The surface keeps its colour for years.',
];

// Every date is counted back from this one, never from today.
const NEWEST = Date.UTC(2026, 11, 1);
const date = (secondsAgo) => new Date(NEWEST - secondsAgo * 1000).toISOString().slice(0, 19).replace('T', ' ');

mkdirSync(values.out, { recursive: true });

/** Writes one table; `rows` yields arrays in the order of `columns`. */
async function table(name, columns, rows) {
    const file = createWriteStream(join(values.out, `${name}.csv`));
    file.write(`${columns.join(',')}\n`);
    let count = 0;
    let block = '';
    for (const row of rows) {
        block += `${row.map((value) => (/[",\n]/.test(String(value)) ? `"${String(value).replaceAll('"', '""')}"` : value)).join(',')}\n`;
        count += 1;
        if (block.length > 1 << 20) {
            if (!file.write(block)) {
                await once(file, 'drain');
            }
            block = '';
        }
    }
    file.end(block);
    await once(file, 'finish');
    console.log(`${name}: ${count}`);
}

const catalog = [];
for (let number = 1; number <= products; number += 1) {
    const name = `${pick(COLORS)} ${pick(MATERIALS)} ${pick(THINGS)} ${number}`;
    catalog.push({ name, price: (Math.floor(random() * 49900) + 100) / 100 });
}

await table(
    'gp247_shop_category',
    ['id', 'alias', 'parent', 'top', 'status', 'sort', 'store_id', 'created_at', 'updated_at'],
    Array.from({ length: CATEGORIES }, (_, at) => [
        id('CAT', at + 1),
        `perf-${at + 1}`,
        0,
        1,
        1,
        at,
        1,
        date(at),
        date(at),
    ]),
);
await table(
    'gp247_shop_category_description',
    ['category_id', 'lang', 'name', 'keyword', 'description'],
    languages.flatMap((lang) =>
        Array.from({ length: CATEGORIES }, (_, at) => [id('CAT', at + 1), lang, `Collection ${at + 1}`, '', '']),
    ),
);
await table(
    'gp247_shop_product',
    [
        'id',
        'sku',
        'price',
        'cost',
        'stock',
        'sold',
        'kind',
        'status',
        'approve',
        'sort',
        'alias',
        'store_id',
        'created_at',
        'updated_at',
    ],
    (function* () {
        for (const [at, product] of catalog.entries()) {
            const [number, cost] = [at + 1, (product.price * 0.6).toFixed(2)];
            // Enough stock for every order a load test places.
            yield [
                id('PRD', number),
                `PERF-${number}`,
                product.price.toFixed(2),
                cost,
                1000000,
                at % 50,
                0,
                1,
                1,
                at % 7,
                `perf-${number}`,
                1,
                date(at * 60),
                date(at * 60),
            ];
        }
    })(),
);
await table(
    'gp247_shop_product_description',
    ['product_id', 'lang', 'name', 'keyword', 'description', 'content'],
    (function* () {
        for (const lang of languages) {
            for (const [at, product] of catalog.entries()) {
                const text = Array.from({ length: 8 }, () => pick(SENTENCES));
                yield [
                    id('PRD', at + 1),
                    lang,
                    product.name,
                    '',
                    text[0],
                    `<p>${text.slice(0, 4).join(' ')}</p><p>${text.slice(4).join(' ')}</p>`,
                ];
            }
        }
    })(),
);
await table(
    'gp247_shop_product_category',
    ['product_id', 'category_id'],
    catalog.map((_, at) => [id('PRD', at + 1), id('CAT', (at % CATEGORIES) + 1)]),
);
await table(
    'gp247_shop_customer',
    [
        'id',
        'first_name',
        'last_name',
        'email',
        'address1',
        'city',
        'phone',
        'country',
        'store_id',
        'status',
        'created_at',
        'updated_at',
    ],
    Array.from({ length: CUSTOMERS }, (_, at) => {
        const number = at + 1;
        return [
            id('CUS', number),
            `Buyer${number}`,
            'Example',
            `buyer${number}@example.com`,
            `${number} Example Street`,
            'Hanoi',
            '0900000000',
            'VN',
            1,
            1,
            date(number * 3600),
            date(number * 3600),
        ];
    }),
);

const ordered = [];
for (let number = 1; number <= orders; number += 1) {
    const items = Array.from({ length: lines }, () => [Math.floor(random() * products), Math.floor(random() * 3) + 1]);
    const subtotal =
        items.reduce((sum, [at, quantity]) => sum + Math.round(catalog[at].price * 100) * quantity, 0) / 100;
    // Half a year of orders, spread evenly.
    ordered.push({
        items,
        subtotal,
        at: date(Math.floor((number * 15552000) / orders)),
        customer: Math.floor(random() * CUSTOMERS) + 1,
    });
}
await table(
    'gp247_shop_order',
    [
        'id',
        'customer_id',
        'domain',
        'subtotal',
        'payment_status',
        'shipping_status',
        'status',
        'total',
        'balance',
        'currency',
        'exchange_rate',
        'first_name',
        'last_name',
        'address1',
        'country',
        'phone',
        'email',
        'payment_method',
        'shipping_method',
        'store_id',
        'created_at',
        'updated_at',
    ],
    (function* () {
        for (const [at, order] of ordered.entries()) {
            const [total, buyer] = [order.subtotal.toFixed(2), order.customer];
            yield [
                id('ORD', at + 1),
                id('CUS', buyer),
                'localhost',
                total,
                1,
                1,
                (at % 5) + 1,
                total,
                total,
                'USD',
                1,
                `Buyer${buyer}`,
                'Example',
                `${buyer} Example Street`,
                'VN',
                '0900000000',
                `buyer${buyer}@example.com`,
                'CashPayment',
                'ShippingStandard',
                1,
                order.at,
                order.at,
            ];
        }
    })(),
);
await table(
    'gp247_shop_order_detail',
    [
        'id',
        'order_id',
        'product_id',
        'name',
        'price',
        'qty',
        'store_id',
        'total_price',
        'sku',
        'currency',
        'exchange_rate',
        'created_at',
        'updated_at',
    ],
    (function* () {
        let number = 0;
        for (const [at, order] of ordered.entries()) {
            for (const [item, quantity] of order.items) {
                number += 1;
                const { name, price } = catalog[item];
                yield [
                    id('ODT', number),
                    id('ORD', at + 1),
                    id('PRD', item + 1),
                    name,
                    price.toFixed(2),
                    quantity,
                    1,
                    ((Math.round(price * 100) * quantity) / 100).toFixed(2),
                    `PERF-${item + 1}`,
                    'USD',
                    1,
                    order.at,
                    order.at,
                ];
            }
        }
    })(),
);
await table(
    'gp247_shop_order_total',
    ['id', 'order_id', 'title', 'code', 'value', 'text', 'sort', 'created_at', 'updated_at'],
    (function* () {
        for (const [at, order] of ordered.entries()) {
            const total = order.subtotal.toFixed(2);
            yield [
                id('OTT', at * 2 + 1),
                id('ORD', at + 1),
                'Sub Total',
                'subtotal',
                total,
                `$${total}`,
                1,
                order.at,
                order.at,
            ];
            yield [
                id('OTT', at * 2 + 2),
                id('ORD', at + 1),
                'Total',
                'total',
                total,
                `$${total}`,
                100,
                order.at,
                order.at,
            ];
        }
    })(),
);
