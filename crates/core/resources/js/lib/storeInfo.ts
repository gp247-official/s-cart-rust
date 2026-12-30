/**
 * State of the "Website information" form (ADR-admin-shell-website-info-screen): what it starts from, what it posts
 * and which changes the administrator must confirm before anything is sent.
 *
 * AI-DLC: unit admin-shell · story US-UI-009
 * @aidlc-unit admin-shell
 * @aidlc-story US-UI-009
 * @aidlc-adr ADR-admin-shell-website-info-screen
 */

/** Texts of the store in one language. */
export type StoreTexts = {
    name: string;
    keyword: string;
    description: string;
    maintain_content: string;
    maintain_note: string;
};

/** The store as the server sends it. */
export type StoreInfo = {
    logo: string;
    icon: string;
    og_image: string;
    phone: string;
    long_phone: string;
    email: string;
    time_active: string;
    address: string;
    office: string;
    warehouse: string;
    domain: string;
    language: string;
    currency: string;
    template: string;
    active: boolean;
    descriptions: Record<string, StoreTexts>;
};

/** Fields the form edits (the maintenance switch is saved on its own). */
export type StoreInfoForm = Omit<StoreInfo, 'active'>;

/** A change to confirm: the message key and what it names. */
export type StoreChange = { messageKey: string; params: Record<string, string> };

/** The form's starting values. */
export function initialForm(info: StoreInfo): StoreInfoForm {
    const { active: _active, ...form } = info;
    return form;
}

/** `form` with `value` in field `field` of language `lang`. */
export function withText(form: StoreInfoForm, lang: string, field: keyof StoreTexts, value: string): StoreInfoForm {
    const texts = form.descriptions[lang];
    return texts ? { ...form, descriptions: { ...form.descriptions, [lang]: { ...texts, [field]: value } } } : form;
}

/** The fields to post: a changed field, or the changed texts of a language. */
export type StoreInfoChanges = Partial<Omit<StoreInfoForm, 'descriptions'>> & {
    descriptions?: Record<string, Partial<StoreTexts>>;
};

/** Entries of `edited` whose value differs from `saved`. */
function changedEntries<T extends Record<string, unknown>>(edited: T, saved: T): Partial<T> {
    return Object.fromEntries(Object.entries(edited).filter(([key, value]) => value !== saved[key])) as Partial<T>;
}

/**
 * What is posted: only what the administrator changed. A page left open must not take back what somebody else, or
 * another tab, saved since.
 */
export function payload(form: StoreInfoForm, saved: StoreInfo): StoreInfoChanges {
    const { descriptions, ...fields } = form;
    const { descriptions: savedTexts, active: _active, ...savedFields } = saved;
    const texts = Object.entries(descriptions)
        .map(([lang, edited]) => [lang, changedEntries(edited, savedTexts[lang] ?? edited)] as const)
        .filter(([, changed]) => Object.keys(changed).length > 0);
    return {
        ...changedEntries(fields, savedFields),
        ...(texts.length > 0 ? { descriptions: Object.fromEntries(texts) } : {}),
    };
}

/** Changes that take effect for customers at once and are asked about first, in the order they are asked. */
export function changesToConfirm(
    form: StoreInfoForm,
    saved: StoreInfo,
    templateLabel: (value: string) => string,
): StoreChange[] {
    const changes: StoreChange[] = [];
    const domain = form.domain.trim();
    if (domain !== saved.domain) {
        changes.push(
            domain === ''
                ? { messageKey: 'admin.store.domain_clear_confirm', params: {} }
                : { messageKey: 'admin.store.domain_confirm', params: { domain } },
        );
    }
    if (form.template !== saved.template) {
        changes.push({
            messageKey: 'admin.store.template_confirm',
            params: { template: templateLabel(form.template) },
        });
    }
    return changes;
}

/** `form` with the domain and the template put back to what is saved, after the administrator declined. */
export function withoutRiskyChanges(form: StoreInfoForm, saved: StoreInfo): StoreInfoForm {
    return { ...form, domain: saved.domain, template: saved.template };
}
