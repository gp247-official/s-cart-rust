// Visitors of a shop that is being updated: nobody may see an error, and nobody may wait long.
//
//   docker run --rm -i --network host -e SHOP=http://localhost:8080 grafana/k6 run - < deploy/tests/open-shop.js
//
// Start it, run `sh site.sh upgrade` and `sh site.sh rollback` meanwhile, and read the last lines: `broken` must be 0.
// SECONDS (120) and VISITORS (20) can be set the same way. Never aim it at a shop that is in use.
import { check, sleep } from 'k6';
import http from 'k6/http';
import { Counter } from 'k6/metrics';

const shop = __ENV.SHOP || 'http://localhost:8080';
const broken = new Counter('broken');

export const options = {
    scenarios: {
        visitors: {
            executor: 'constant-vus',
            vus: Number(__ENV.VISITORS || 20),
            duration: `${__ENV.SECONDS || 120}s`,
        },
    },
    thresholds: { broken: ['count==0'] },
};

// No answer, a failing server and a refused form are all broken for the visitor.
function visit(response, what) {
    if (!check(response, { [what]: (r) => r.status > 0 && r.status < 400 })) {
        broken.add(1);
        console.error(`${what}: ${response.status} ${response.error}`);
    }
}

export default function () {
    visit(http.get(`${shop}/`), 'home page');
    visit(http.get(`${shop}/search?keyword=shirt`), 'search');
    // A form cannot be sent twice by a proxy, so it shows what a plain page would hide.
    visit(
        http.post(
            `${shop}/customer/logout`,
            {},
            { headers: { Origin: shop, 'Sec-Fetch-Site': 'same-origin' }, redirects: 0 },
        ),
        'form',
    );
    visit(http.get(`${shop}/gp247_admin/auth/login`), 'admin');
    sleep(0.1);
}
