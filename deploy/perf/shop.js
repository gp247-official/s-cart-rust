// How fast a shop answers, on the made-up data of `generate.mjs`. How to run it: README.md next to this file.
//
// WHAT says what is measured: `home`, `category`, `product`, `search`, `buy` (from an empty cart to a placed order),
// `admin-orders` or `admin-products`. With RATE, that many of them begin every second whether or not the shop keeps up;
// without it, VISITORS go on without a pause, which shows how much the shop can take. Never aim it at a shop in use:
// `buy` places real orders.
import { check, fail } from 'k6';
import exec from 'k6/execution';
import http from 'k6/http';
import { Trend } from 'k6/metrics';

const shop = __ENV.SHOP || 'http://localhost:8080';
const what = __ENV.WHAT || 'home';
const seconds = Number(__ENV.SECONDS || 60);
const rate = Number(__ENV.RATE || 0);
const visitors = Number(__ENV.VISITORS || 20);
const products = Number(__ENV.PRODUCTS || 10000);
const suffix = __ENV.SUFFIX || '';
/** Pages one visitor opens before somebody else comes. */
const VISIT = 10;

const answer = new Trend('answer', true);
const placed = new Trend('placed', true);

export const options = {
    // Ports of the shop as the address says, containers of a test network as TARGET says (`172.30.91.250:80`).
    hosts: __ENV.TARGET ? { [shop.replace(/^https?:\/\//, '')]: __ENV.TARGET } : {},
    // A visitor who comes back keeps their session, as a browser does; one who buys starts anew each time.
    noCookiesReset: what !== 'buy',
    scenarios: {
        [what]: rate
            ? {
                  executor: 'constant-arrival-rate',
                  rate,
                  duration: `${seconds}s`,
                  preAllocatedVUs: Math.max(20, rate),
                  maxVUs: 400,
              }
            : { executor: 'constant-vus', vus: visitors, duration: `${seconds}s` },
    },
    summaryTrendStats: ['med', 'p(95)', 'p(99)', 'max'],
};

/** A whole number from 1 to `most`. */
const upTo = (most) => Math.floor(Math.random() * most) + 1;
/** One of `list`. */
const pick = (list) => list[upTo(list.length) - 1];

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

/** The headers of a browser at an address of its own: a shop counts attempts by address. */
function browser(number) {
    const address = `198.18.${(number >> 8) & 255}.${number & 255}`;
    // Every browser says where a request comes from, and a shop refuses forms that do not.
    return {
        Origin: shop,
        'Sec-Fetch-Site': 'same-origin',
        'X-Forwarded-For': address,
        'User-Agent': 'Mozilla/5.0 (load test)',
    };
}

/** Opens `path`; the page must hold `expected`. */
function open(path, headers, expected) {
    const response = http.get(`${shop}${path}`, { headers });
    const good = check(response, {
        [`${path.replace(/[0-9]+|\?.*/g, '')} is right`]: (r) => r.status === 200 && r.body.includes(expected),
    });
    if (!good) {
        fail(`${path}: ${response.status} ${response.url}`);
    }
    return response;
}

/** The fields the form that goes to `action` already holds, and the token of the page if the shop uses one. */
function fields(page, action) {
    const held = {};
    const token = page.html('meta[name="csrf-token"]').attr('content');
    if (token) {
        held._token = token;
    }
    page.html(`form[action*="${action}"]`)
        .find('input[type="hidden"]')
        .each((_, input) => {
            held[input.getAttribute('name')] = input.getAttribute('value') || '';
        });
    return held;
}

/** Buys one product as a guest: the product page, the cart, the address, the confirmation, the order. */
function buy() {
    const headers = browser(exec.scenario.iterationInTest);
    const product = open(`/product/perf-${upTo(products)}${suffix}`, headers, 'cart_add');
    const cart = http.post(`${shop}/cart_add`, { ...fields(product, 'cart_add'), qty: '1' }, { headers });
    const basket =
        cart.url.includes('/cart') && cart.status === 200 ? cart : open(`/cart${suffix}`, headers, 'checkout-prepare');
    const checkout = http.post(`${shop}/checkout-prepare`, fields(basket, 'checkout-prepare'), { headers });
    const address = {
        ...fields(checkout, 'checkout-process'),
        step: 'address',
        first_name: 'Ana',
        last_name: 'Lee',
        email: 'ana@example.com',
        phone: '0901234567',
        address1: '1 Main St',
        country: 'US',
    };
    const confirm = http.post(`${shop}/checkout-process`, address, { headers });
    const order = fields(confirm, 'order-add');
    const done = http.post(`${shop}/order-add`, order, { headers, redirects: 0 });
    const good = check(done, { 'the order is placed': (r) => String(r.headers.Location).includes('order-success') });
    if (!good) {
        fail(
            `order: ${done.status} to ${done.headers.Location}; cart ${cart.url}, checkout ${checkout.url}, confirm ${confirm.url}`,
        );
    }
    placed.add(done.timings.waiting);
}

/** Signs in to the admin area; the cookies serve every visitor of the test. */
export function setup() {
    if (!what.startsWith('admin-')) {
        return {};
    }
    const headers = browser(1);
    const login = http.get(`${shop}/gp247_admin/auth/login`, { headers });
    const answered = http.post(
        `${shop}/gp247_admin/auth/login`,
        { ...fields(login, 'login'), username: __ENV.ADMIN || 'admin', password: __ENV.ADMIN_PASSWORD },
        { headers },
    );
    if (answered.url.includes('auth/login') || answered.status !== 200) {
        fail(`signing in: ${answered.status} ${answered.url}`);
    }
    const cookies = {};
    for (const [name, [value]] of Object.entries(http.cookieJar().cookiesForURL(`${shop}/gp247_admin`))) {
        cookies[name] = value;
    }
    return cookies;
}

const PAGES = {
    home: () => ['/', 'perf-'],
    category: () => [`/category/perf-${upTo(10)}${suffix}?page=${upTo(10)}`, '/product/perf-'],
    product: () => [`/product/perf-${upTo(products)}${suffix}`, 'cart_add'],
    search: () => [`/search${suffix}?keyword=${pick(MATERIALS)}+${pick(THINGS)}`, '/product/perf-'],
    'admin-orders': () => [`/gp247_admin/order?per_page=50&page=${upTo(20)}`, '@example.com'],
    'admin-products': () => [`/gp247_admin/product?per_page=50&page=${upTo(20)}`, 'PERF-'],
};

export default function (cookies) {
    if (what === 'buy') {
        buy();
        return;
    }
    const jar = http.cookieJar();
    if (exec.vu.iterationInScenario % VISIT === 0) {
        jar.clear(shop);
    }
    for (const [name, value] of Object.entries(cookies)) {
        jar.set(shop, name, value);
    }
    const [path, expected] = PAGES[what]();
    answer.add(open(path, browser(what.startsWith('admin-') ? 1 : exec.vu.idInTest), expected).timings.waiting);
}

/** One line of JSON, so that runs can be put side by side. */
export function handleSummary({ metrics, state }) {
    const times = (metrics[what === 'buy' ? 'placed' : 'answer'] || { values: {} }).values;
    const round = (value) => (value === undefined ? null : Math.round(value * 10) / 10);
    const asked = metrics.iterations ? metrics.iterations.values.count : 0;
    const right = metrics.checks ? metrics.checks.values.fails === 0 : false;
    const line = {
        what,
        rate: rate || `${visitors} visitors`,
        perSecond: round(asked / (state.testRunDurationMs / 1000)),
        median: round(times.med),
        p95: round(times['p(95)']),
        p99: round(times['p(99)']),
        max: round(times.max),
        wrong: metrics.checks ? metrics.checks.values.fails : null,
        dropped: metrics.dropped_iterations ? metrics.dropped_iterations.values.count : 0,
        right,
    };
    return { stdout: `${JSON.stringify(line)}\n` };
}
