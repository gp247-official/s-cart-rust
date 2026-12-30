/*
 * Storefront script of the base screens (no library). Forms marked `data-gp247-ajax` are sent with fetch and the
 * header `HX-Request: true`; the server answers with the cart page, whose `data-gp247-region` replaces the same
 * region of the current page, and an `HX-Trigger` header whose events are fired on `document`
 * (`gp247:cart-updated`, `gp247:list-updated`, `gp247:commerce`). Without JavaScript, or when the request fails, the
 * form is sent as usual.
 * Templates using htmx or Alpine can call the same endpoints.
 *
 * Parts of a page become easier to use when the script runs, and work without it:
 *   `data-gp247-price`  one box `price` typed as `min__max` becomes two boxes, from and to;
 *   `data-gp247-qty`    a quantity gets a button on each side (their names in `data-less` and `data-more`).
 */
(function () {
    'use strict';

    function regions(root) {
        var found = {};
        root.querySelectorAll('[data-gp247-region]').forEach(function (node) {
            found[node.getAttribute('data-gp247-region')] = node;
        });
        return found;
    }

    function fireTriggers(header) {
        if (!header) {
            return;
        }
        var events;
        try {
            events = JSON.parse(header);
        } catch {
            return;
        }
        Object.keys(events).forEach(function (name) {
            document.dispatchEvent(new CustomEvent(name, { detail: events[name] }));
        });
    }

    /** Puts `message` in `node`; emptied first, so that the same message is shown and read out again. */
    function say(node, message) {
        node.textContent = '';
        window.requestAnimationFrame(function () {
            node.textContent = message || '';
        });
    }

    /** Shows how many there are in a list; `data-empty` marks none, so that a template can hide the zero. */
    function count(node, number) {
        node.textContent = number;
        node.toggleAttribute('data-empty', !Number(number));
    }

    /** Joins the two price boxes into the `min__max` the server reads; empty when neither is filled in. */
    function joinPrice(range) {
        var min = range.querySelector('[data-gp247-price-min]').value.trim();
        var max = range.querySelector('[data-gp247-price-max]').value.trim();
        range.querySelector('[name="price"]').value = min || max ? min + '__' + max : '';
    }

    /** Shows the two price boxes of `root` in place of the single one. */
    function splitPrices(root) {
        root.querySelectorAll('[data-gp247-price]').forEach(function (range) {
            range.querySelector('[data-gp247-price-raw]').hidden = true;
            range.querySelectorAll('[data-gp247-price-box]').forEach(function (box) {
                box.hidden = false;
            });
        });
    }

    /** A button changing the quantity of `input` by `step`. */
    function stepButton(input, step, name) {
        var button = document.createElement('button');
        button.type = 'button';
        button.textContent = step > 0 ? '+' : '\u2212';
        button.setAttribute('aria-label', name || button.textContent);
        button.addEventListener('click', function () {
            if (step > 0) {
                input.stepUp();
            } else {
                input.stepDown();
            }
            input.dispatchEvent(new Event('change', { bubbles: true }));
        });
        return button;
    }

    /** Puts a button on each side of the quantities of `root`. */
    function addStepButtons(root) {
        root.querySelectorAll('[data-gp247-qty]').forEach(function (box) {
            var input = box.querySelector('input');
            if (!input || box.querySelector('button')) {
                return;
            }
            box.prepend(stepButton(input, -1, box.getAttribute('data-less')));
            box.append(stepButton(input, 1, box.getAttribute('data-more')));
        });
    }

    function enhance(root) {
        splitPrices(root);
        addStepButtons(root);
    }

    function swap(html) {
        var incoming = regions(new DOMParser().parseFromString(html, 'text/html'));
        var current = regions(document);
        Object.keys(incoming).forEach(function (name) {
            if (current[name]) {
                enhance(incoming[name]);
                current[name].replaceWith(incoming[name]);
            }
        });
    }

    document.addEventListener('submit', function (event) {
        var form = event.target;
        if (form instanceof HTMLFormElement) {
            form.querySelectorAll('[data-gp247-price]').forEach(joinPrice);
        }
        if (!(form instanceof HTMLFormElement) || !form.hasAttribute('data-gp247-ajax') || !window.fetch) {
            return;
        }
        event.preventDefault();
        fetch(form.action, {
            method: 'POST',
            body: new FormData(form),
            headers: { 'HX-Request': 'true', Accept: 'text/html' },
            credentials: 'same-origin',
        })
            .then(function (response) {
                // A sign-in, a confirmation or the next checkout step: the server names the page to open.
                var target = response.headers.get('HX-Redirect');
                if (target) {
                    window.location.assign(target);
                    return null;
                }
                // WHY: an expired form (403), a throttled click (429) or a server error must not fail silently; the plain
                // submit shows the server's own page.
                if (!response.ok) {
                    throw new Error('HTTP ' + response.status);
                }
                fireTriggers(response.headers.get('HX-Trigger'));
                return response.text();
            })
            .then(function (html) {
                if (html !== null) {
                    swap(html);
                }
            })
            .catch(function () {
                form.removeAttribute('data-gp247-ajax');
                form.submit();
            });
    });

    // A wish or comparison list changed: show the form matching the new state, update the count and say what happened.
    document.addEventListener('gp247:list-updated', function (event) {
        var detail = event.detail || {};
        if (detail.product_id) {
            var key = window.CSS && CSS.escape ? CSS.escape(detail.list + ':' + detail.product_id) : '';
            var forms = document.querySelectorAll('[data-gp247-list="' + key + '"]');
            var focused = null;
            forms.forEach(function (form) {
                var adds = form.getAttribute('data-gp247-list-action') === 'add';
                if (form.contains(document.activeElement)) {
                    focused = form;
                }
                form.hidden = adds === Boolean(detail.in_list);
            });
            // Keyboard users keep their place: the focus moves to the button that took the hidden one's place.
            if (focused && focused.hidden) {
                var next = focused.parentNode.querySelector('[data-gp247-list="' + key + '"]:not([hidden]) button');
                if (next) {
                    next.focus();
                }
            }
        }
        document.querySelectorAll('[data-gp247-' + detail.list + '-count]').forEach(function (node) {
            count(node, detail.count);
        });
        document.querySelectorAll('[data-gp247-list-message]').forEach(function (node) {
            say(node, detail.message);
        });
    });

    document.addEventListener('gp247:cart-updated', function (event) {
        document.querySelectorAll('[data-gp247-cart-count]').forEach(function (node) {
            count(node, event.detail.count);
        });
        document.querySelectorAll('[data-gp247-cart-message]').forEach(function (node) {
            say(node, event.detail.message);
        });
    });

    enhance(document);
})();
