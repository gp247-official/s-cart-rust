/**
 * Address block of S-Cart storefront forms (Unit shop-address, ADR-shop-address-form-block-react-jinja): turns the
 * list fields printed by `common/shop_address_fields.html` into searchable comboboxes loaded level by level from the read-only
 * address endpoints, clears lower levels when an upper level changes, and runs the postcode lookup. Same rules as
 * the admin React block (accent- and case-insensitive search, ↑ ↓ Enter Esc). Another country rebuilds the block with
 * the fields of that country. A list that cannot be loaded or a parent typed by hand turns the field into a typed
 * input: the server matches typed names.
 * Text is only ever set with `textContent`.
 *
 * AI-DLC: unit shop-address · story US-shop-address-dependent-select
 * @aidlc-unit shop-address
 * @aidlc-story US-shop-address-dependent-select
 * @aidlc-story US-shop-address-postcode-lookup
 * @aidlc-story US-shop-address-free-text-fallback
 */
(function () {
    'use strict';

    /** Styles of the combobox list, light and dark, so templates need no rebuilt CSS. */
    var STYLE =
        '.gp247-addr-field{position:relative}' +
        '.gp247-addr-list{position:absolute;z-index:20;top:100%;left:0;right:0;max-height:15rem;overflow:auto;margin:.25rem 0 0;padding:.25rem 0;list-style:none;background:#fff;border:1px solid #d1d5db;border-radius:.375rem;box-shadow:0 4px 12px rgba(0,0,0,.08)}' +
        '.gp247-addr-option{padding:.4rem .75rem;cursor:pointer}' +
        '.gp247-addr-option.is-active,.gp247-addr-option:hover{background:#4f46e5;color:#fff}' +
        '.gp247-addr-empty{padding:.4rem .75rem;color:#6b7280}' +
        '@media (prefers-color-scheme:dark){.gp247-addr-list{background:#1f2937;border-color:#4b5563;color:#f3f4f6}}';

    /** Adds the styles once. */
    function addStyle() {
        if (document.getElementById('gp247-addr-style')) {
            return;
        }
        var style = document.createElement('style');
        style.id = 'gp247-addr-style';
        style.textContent = STYLE;
        document.head.appendChild(style);
    }

    /** Lower case without diacritics (đ included), other characters as single spaces. */
    function fold(text) {
        return String(text)
            .normalize('NFD')
            .replace(/\p{M}/gu, '')
            .toLowerCase()
            .replace(/đ/g, 'd')
            .replace(/[^\p{L}\p{N}]+/gu, ' ')
            .trim();
    }

    /** JSON of an endpoint, `null` on any failure. */
    function getJson(url) {
        return fetch(url, { headers: { Accept: 'application/json' } })
            .then(function (response) {
                return response.ok ? response.json() : null;
            })
            .catch(function () {
                return null;
            });
    }

    /** URL of an endpoint with its parameters (empty ones left out). */
    function endpointUrl(base, path, params) {
        var query = new URLSearchParams();
        Object.keys(params).forEach(function (key) {
            if (params[key]) {
                query.set(key, params[key]);
            }
        });
        return base + '/' + path + '?' + query.toString();
    }

    /**
     * Turns the country `<select>` into a searchable combobox. The select stays the submitted field (hidden); a pick
     * sets it and fires `change` like a choice in the select would.
     */
    function enhanceCountry(select, texts) {
        var choices = Array.prototype.slice
            .call(select.options)
            .filter(function (o) {
                return o.value !== '';
            })
            .map(function (o) {
                return { code: o.value, name: o.textContent };
            });
        var current = function () {
            var found = choices.filter(function (c) {
                return c.code === select.value;
            })[0];
            return found ? found.name : '';
        };
        var box = document.createElement('input');
        box.id = select.id + '-search';
        box.className = select.className;
        box.autocomplete = 'off';
        box.setAttribute('role', 'combobox');
        box.setAttribute('aria-autocomplete', 'list');
        box.setAttribute('aria-expanded', 'false');
        box.setAttribute('placeholder', texts.search);
        box.setAttribute('data-testid', select.getAttribute('data-testid') + '-search');
        box.value = current();
        var list = document.createElement('ul');
        list.className = 'gp247-addr-list';
        list.id = select.id + '-list';
        list.setAttribute('role', 'listbox');
        list.hidden = true;
        box.setAttribute('aria-controls', list.id);
        // WHY: a hidden control cannot show the browser's message; the visible box asks for the country instead.
        box.required = select.required;
        select.required = false;
        select.hidden = true;
        select.parentNode.insertBefore(box, select);
        select.parentNode.insertBefore(list, select);
        var shown = [];
        var highlight = -1;

        function render() {
            list.textContent = '';
            var query = box.value === current() ? '' : fold(box.value);
            shown = choices.filter(function (c) {
                return query === '' || fold(c.name).indexOf(query) >= 0 || fold(c.code) === query;
            });
            if (!shown.length) {
                var empty = document.createElement('li');
                empty.className = 'gp247-addr-empty';
                empty.textContent = texts.noMatch;
                list.appendChild(empty);
            }
            shown.forEach(function (choice, index) {
                var item = document.createElement('li');
                item.id = select.id + '-option-' + index;
                item.setAttribute('role', 'option');
                item.setAttribute('aria-selected', index === highlight ? 'true' : 'false');
                item.setAttribute('data-testid', select.getAttribute('data-testid') + '-option-' + choice.code);
                item.className = index === highlight ? 'gp247-addr-option is-active' : 'gp247-addr-option';
                item.textContent = choice.name;
                item.addEventListener('mousedown', function (event) {
                    event.preventDefault();
                    pick(choice);
                });
                list.appendChild(item);
            });
        }

        function open(state) {
            list.hidden = !state;
            box.setAttribute('aria-expanded', state ? 'true' : 'false');
            if (state) {
                render();
            }
        }

        function pick(choice) {
            select.value = choice.code;
            box.value = choice.name;
            open(false);
            select.dispatchEvent(new Event('change', { bubbles: true }));
        }

        box.addEventListener('focus', function () {
            open(true);
        });
        box.addEventListener('input', function () {
            highlight = -1;
            open(true);
        });
        box.addEventListener('blur', function () {
            box.value = current();
            open(false);
        });
        box.addEventListener('keydown', function (event) {
            if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
                event.preventDefault();
                var count = shown.length;
                highlight =
                    count === 0
                        ? -1
                        : event.key === 'ArrowDown'
                          ? (highlight + 1) % count
                          : highlight <= 0
                            ? count - 1
                            : highlight - 1;
                open(true);
            } else if (event.key === 'Enter' && !list.hidden && shown[highlight]) {
                event.preventDefault();
                pick(shown[highlight]);
            } else if (event.key === 'Escape') {
                box.value = current();
                open(false);
            }
        });
    }

    /** The fields as plain typed inputs: no list, no codes. */
    function typedFields(fields) {
        return fields.map(function (field) {
            var typed = {};
            Object.keys(field).forEach(function (key) {
                typed[key] = field[key];
            });
            typed.mapped = Boolean(field.component) || Boolean(field.mapped);
            typed.component = null;
            typed.parent_field = null;
            typed.input = 'text';
            typed.editable = true;
            return typed;
        });
    }

    /** Makes `wrapper` (a copy without its listeners) the input of `field`; `keep` keeps the typed value. */
    function dress(wrapper, field, area, config, keep) {
        wrapper
            .querySelectorAll(
                '.gp247-addr-list, datalist, .gp247-addr-hint, .gp247-addr-error, .gp247-addr-button, .gp247-addr-message',
            )
            .forEach(function (node) {
                node.remove();
            });
        wrapper.querySelectorAll('input[type="hidden"]').forEach(function (node) {
            node.remove();
        });
        var id = area + '-address-' + field.name;
        var box = wrapper.querySelector('input');
        [
            'list',
            'role',
            'aria-autocomplete',
            'aria-controls',
            'aria-expanded',
            'aria-activedescendant',
            'placeholder',
            'readonly',
        ].forEach(function (name) {
            box.removeAttribute(name);
        });
        wrapper.setAttribute('data-field', field.name);
        box.id = id;
        box.name = field.name;
        box.disabled = false;
        box.required = Boolean(field.required);
        box.readOnly = field.editable === false;
        box.setAttribute('data-testid', id);
        box.setAttribute('data-gp247-address-input', field.input);
        if (!keep) {
            box.value = '';
        }
        if (field.component && field.input !== 'lookup') {
            var code = document.createElement('input');
            code.type = 'hidden';
            code.name = field.name + '_code';
            box.parentNode.insertBefore(code, box.nextSibling);
        }
        if (field.input === 'lookup') {
            var button = document.createElement('button');
            button.type = 'button';
            button.className = 'gp247-addr-button';
            button.setAttribute('data-gp247-address-lookup', field.name);
            button.setAttribute('data-testid', id + '-lookup');
            button.textContent = config.texts.lookup;
            box.parentNode.insertBefore(button, box.nextSibling);
            var message = document.createElement('span');
            message.className = 'gp247-addr-message';
            message.setAttribute('data-gp247-address-message', field.name);
            message.setAttribute('data-testid', id + '-message');
            wrapper.appendChild(message);
        }
    }

    /**
     * Rearranges the printed fields for another country: same markup, the labels, order and kinds of `fields`. What was
     * typed in a field the two countries write freely stays; a value picked from a list of the other country goes.
     */
    function rebuild(block, before, after) {
        var area = (block.getAttribute('data-testid') || 'address').replace(/-address$/, '');
        var old = {};
        before.fields.forEach(function (field) {
            old[field.name] = field;
        });
        var wrappers = {};
        var model = null;
        block.querySelectorAll('[data-field]').forEach(function (node) {
            var name = node.getAttribute('data-field');
            wrappers[name] = node;
            if (name !== 'country') {
                model = model || node;
            }
        });
        after.fields.forEach(function (field) {
            var wrapper = wrappers[field.name];
            if (field.name !== 'country') {
                var source = wrapper || model;
                if (!source) {
                    return;
                }
                var copy = source.cloneNode(true);
                var previous = old[field.name];
                var listed = field.component || !previous || previous.component || previous.mapped;
                dress(copy, field, area, after, Boolean(wrapper) && !listed);
                if (wrapper) {
                    wrapper.remove();
                }
                wrapper = copy;
            }
            if (!wrapper) {
                return;
            }
            var label = wrapper.querySelector('label');
            if (label) {
                label.textContent = field.label + (field.required ? ' *' : '');
                if (field.name !== 'country') {
                    label.htmlFor = area + '-address-' + field.name;
                }
            }
            delete wrappers[field.name];
            block.appendChild(wrapper);
        });
        Object.keys(wrappers).forEach(function (name) {
            wrappers[name].remove();
        });
    }

    /** Wires one address block and rebuilds it when another country is chosen. */
    function setUp(block) {
        var configNode = block.querySelector('[data-gp247-address-config]');
        if (!configNode) {
            return;
        }
        var config = JSON.parse(configNode.textContent || '{}');
        config.fields = config.fields || [];
        config.root_options = config.root_options || {};
        var country = block.querySelector('[name="country"]');
        var request = 0;
        wire(block, config);
        if (!country) {
            return;
        }
        if (country.tagName === 'SELECT') {
            enhanceCountry(country, config.texts);
        }

        /** Shows `fields` for country `code`. */
        function show(code, fields) {
            var next = {};
            Object.keys(config).forEach(function (key) {
                next[key] = config[key];
            });
            next.country = code;
            next.fields = fields;
            next.root_options = {};
            rebuild(block, config, next);
            config = next;
            wire(block, config);
        }

        country.addEventListener('change', function () {
            var code = country.value.trim().toUpperCase();
            request += 1;
            var mine = request;
            if (code === String(config.country || '').toUpperCase()) {
                return;
            }
            if (code === '') {
                show('', typedFields(config.fields));
                return;
            }
            void getJson(
                endpointUrl(config.endpoint, 'schema', { country: code, context: config.context, lang: config.locale }),
            ).then(function (answer) {
                if (mine !== request) {
                    return;
                }
                // WHY: without an answer every field is typed; the server matches names and says what is missing.
                show(code, answer && answer.fields ? answer.fields : typedFields(config.fields));
            });
        });
    }

    /** Wires the list and lookup fields of `block` as `config` describes them. */
    function wire(block, config) {
        var fields = config.fields;
        var comboboxes = {};

        function input(name) {
            return block.querySelector('[name="' + name + '"]');
        }

        function value(name) {
            var element = input(name);
            return element ? element.value : '';
        }

        function childrenOf(name) {
            var out = [];
            var frontier = [name];
            while (frontier.length) {
                var fresh = fields
                    .filter(function (f) {
                        return f.parent_field && frontier.indexOf(f.parent_field) >= 0 && out.indexOf(f.name) < 0;
                    })
                    .map(function (f) {
                        return f.name;
                    });
                out = out.concat(fresh);
                frontier = fresh;
            }
            return out;
        }

        function setValue(name, text, code) {
            var visible = input(name);
            var hidden = input(name + '_code');
            if (visible) {
                visible.value = text;
            }
            if (hidden) {
                hidden.value = code;
            }
            if (comboboxes[name]) {
                comboboxes[name].chosen(text);
            }
            var hint = block.querySelector('[data-gp247-address-unmatched="' + name + '"]');
            if (hint) {
                hint.hidden = code !== '' || text === '';
            }
        }

        function reloadBelow(name, keep) {
            childrenOf(name).forEach(function (child) {
                if (!keep || keep.indexOf(child) < 0) {
                    setValue(child, '', '');
                }
                if (comboboxes[child]) {
                    comboboxes[child].reload();
                }
            });
        }

        fields
            .filter(function (f) {
                return f.input === 'select';
            })
            .forEach(function (field) {
                var element = input(field.name);
                if (!element) {
                    return;
                }
                var list = document.createElement('ul');
                list.className = 'gp247-addr-list';
                list.setAttribute('role', 'listbox');
                list.id = element.id + '-list';
                list.hidden = true;
                list.setAttribute('data-testid', element.id + '-list');
                element.parentNode.insertBefore(list, element.nextSibling);
                var options = [];
                var shown = [];
                var highlight = -1;
                var chosen = element.value;
                var typed = false;
                var request = 0;

                /** Turns the field into a plain typed input (or back into a combobox). */
                function setTyped(state) {
                    typed = state;
                    list.hidden = true;
                    if (state) {
                        element.removeAttribute('role');
                        element.removeAttribute('aria-expanded');
                        element.removeAttribute('placeholder');
                        element.disabled = false;
                    } else {
                        element.removeAttribute('list');
                        element.setAttribute('role', 'combobox');
                        element.setAttribute('aria-autocomplete', 'list');
                        element.setAttribute('aria-controls', list.id);
                        element.setAttribute('aria-expanded', 'false');
                        element.setAttribute('placeholder', config.texts.search);
                    }
                }

                function render() {
                    list.textContent = '';
                    var query = element.value === chosen ? '' : fold(element.value);
                    shown = options.filter(function (o) {
                        return query === '' || fold(o.name).indexOf(query) >= 0;
                    });
                    if (!shown.length) {
                        var empty = document.createElement('li');
                        empty.className = 'gp247-addr-empty';
                        empty.textContent = config.texts.noMatch;
                        list.appendChild(empty);
                    }
                    shown.forEach(function (option, index) {
                        var item = document.createElement('li');
                        item.id = element.id + '-option-' + index;
                        item.setAttribute('role', 'option');
                        item.setAttribute('aria-selected', index === highlight ? 'true' : 'false');
                        item.setAttribute('data-testid', element.id + '-option-' + option.code);
                        item.className = index === highlight ? 'gp247-addr-option is-active' : 'gp247-addr-option';
                        item.textContent = option.name;
                        item.addEventListener('mousedown', function (event) {
                            event.preventDefault();
                            pick(option);
                        });
                        list.appendChild(item);
                    });
                    if (highlight >= 0 && shown[highlight]) {
                        element.setAttribute('aria-activedescendant', element.id + '-option-' + highlight);
                    } else {
                        element.removeAttribute('aria-activedescendant');
                    }
                }

                function open(state) {
                    if (typed) {
                        return;
                    }
                    list.hidden = !state;
                    element.setAttribute('aria-expanded', state ? 'true' : 'false');
                    if (state) {
                        render();
                    }
                }

                function pick(option) {
                    setValue(field.name, option.name, option.code);
                    open(false);
                    reloadBelow(field.name);
                }

                function reload() {
                    request += 1;
                    var mine = request;
                    options = [];
                    chosen = element.value;
                    var parentCode = field.parent_field ? value(field.parent_field + '_code') : '';
                    var parentName = field.parent_field ? value(field.parent_field).trim() : '';
                    if (field.parent_field && parentCode === '') {
                        // WHY: a parent typed by hand has no code to list children under: type the child too.
                        setTyped(parentName !== '');
                        element.disabled = parentName === '';
                        return;
                    }
                    setTyped(false);
                    element.disabled = false;
                    var root = !field.parent_field && config.root_options[field.name];
                    if (root) {
                        options = root;
                        return;
                    }
                    void getJson(
                        endpointUrl(config.endpoint, 'options', {
                            country: config.country,
                            component: field.component,
                            parent: parentCode,
                            lang: config.locale,
                        }),
                    ).then(function (answer) {
                        if (mine !== request) {
                            return;
                        }
                        if (!answer || answer.fallback) {
                            setTyped(true);
                            reloadBelow(field.name, childrenOf(field.name));
                            return;
                        }
                        options = answer.options || [];
                    });
                }

                element.addEventListener('focus', function () {
                    open(true);
                });
                element.addEventListener('input', function () {
                    if (typed) {
                        var hidden = input(field.name + '_code');
                        if (hidden) {
                            hidden.value = '';
                        }
                        chosen = element.value;
                        reloadBelow(field.name, childrenOf(field.name));
                        return;
                    }
                    highlight = -1;
                    open(true);
                });
                element.addEventListener('blur', function () {
                    if (typed) {
                        return;
                    }
                    // WHY: typing without picking keeps the previous value (the list decides).
                    element.value = chosen;
                    open(false);
                });
                element.addEventListener('keydown', function (event) {
                    if (typed) {
                        return;
                    }
                    if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
                        event.preventDefault();
                        var count = shown.length;
                        highlight =
                            count === 0
                                ? -1
                                : event.key === 'ArrowDown'
                                  ? (highlight + 1) % count
                                  : highlight <= 0
                                    ? count - 1
                                    : highlight - 1;
                        open(true);
                    } else if (event.key === 'Enter' && !list.hidden && shown[highlight]) {
                        event.preventDefault();
                        pick(shown[highlight]);
                    } else if (event.key === 'Escape') {
                        element.value = chosen;
                        open(false);
                    }
                });
                comboboxes[field.name] = {
                    reload: reload,
                    chosen: function (text) {
                        chosen = text;
                    },
                };
            });

        Object.keys(comboboxes).forEach(function (name) {
            comboboxes[name].reload();
        });

        block.querySelectorAll('[data-gp247-address-lookup]').forEach(function (button) {
            var name = button.getAttribute('data-gp247-address-lookup');
            var message = block.querySelector('[data-gp247-address-message="' + name + '"]');
            function say(text) {
                if (message) {
                    message.textContent = text;
                }
            }
            function apply(suggestion) {
                var filled = [];
                fields.forEach(function (field) {
                    var found = field.component && suggestion.components[field.component];
                    if (found && field.input !== 'lookup') {
                        setValue(field.name, found.name, found.code || '');
                        filled.push(field.name);
                    }
                });
                filled.forEach(function (field) {
                    reloadBelow(field, filled);
                });
            }
            button.addEventListener('click', function () {
                void getJson(
                    endpointUrl(config.endpoint, 'lookup', {
                        country: config.country,
                        postcode: value(name),
                        lang: config.locale,
                    }),
                ).then(function (answer) {
                    if (!answer || answer.fallback) {
                        say(config.texts.lookupFallback);
                    } else if (!answer.suggestions.length) {
                        say(config.texts.lookupNone);
                    } else if (answer.suggestions.length === 1) {
                        say('');
                        apply(answer.suggestions[0]);
                    } else {
                        say(config.texts.lookupChoose);
                        answer.suggestions.forEach(function (suggestion, index) {
                            var choice = document.createElement('button');
                            choice.type = 'button';
                            choice.className = 'gp247-addr-button';
                            choice.setAttribute(
                                'data-testid',
                                button.getAttribute('data-testid') + '-suggestion-' + index,
                            );
                            choice.textContent = Object.keys(suggestion.components)
                                .map(function (key) {
                                    return suggestion.components[key].name;
                                })
                                .join(', ');
                            choice.addEventListener('click', function () {
                                apply(suggestion);
                                say('');
                            });
                            if (message) {
                                message.appendChild(choice);
                            }
                        });
                    }
                });
            });
        });
    }

    if (document.querySelector('[data-gp247-address]')) {
        addStyle();
    }
    document.querySelectorAll('[data-gp247-address]').forEach(setUp);
})();
