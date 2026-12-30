import { describe, expect, it } from 'vitest';
import { changesToConfirm, initialForm, payload, withoutRiskyChanges, withText, type StoreInfo } from './storeInfo';

const texts = { name: 'Shop', keyword: '', description: '', maintain_content: '', maintain_note: '' };
const saved: StoreInfo = {
    logo: '/s-cart/logo.png',
    icon: '',
    og_image: '',
    phone: '',
    long_phone: '',
    email: '',
    time_active: '',
    address: '',
    office: '',
    warehouse: '',
    domain: 'main.test',
    language: 'en',
    currency: 'USD',
    template: 'GP247Front',
    active: true,
    descriptions: { en: texts },
};
const label = (value: string) => `${value} name`;

describe('website information form', () => {
    it('starts from the store without the maintenance switch', () => {
        expect(initialForm(saved)).not.toHaveProperty('active');
        expect(initialForm(saved).domain).toBe('main.test');
    });

    it('changes one text of one language and leaves the original alone', () => {
        const form = initialForm(saved);
        const next = withText(form, 'en', 'name', 'New');
        expect(next.descriptions.en?.name).toBe('New');
        expect(form.descriptions.en?.name).toBe('Shop');
        expect(withText(form, 'xx', 'name', 'New')).toBe(form);
    });

    it('posts only what was changed, so an old page takes nothing back', () => {
        const form = initialForm(saved);
        expect(payload(form, saved)).toEqual({});
        expect(payload({ ...form, phone: '1', logo: '' }, saved)).toEqual({ phone: '1', logo: '' });
        expect(payload(withText(form, 'en', 'maintain_note', 'Back at 5'), saved)).toEqual({
            descriptions: { en: { maintain_note: 'Back at 5' } },
        });
    });

    it('asks before changing the domain or the template, and only then', () => {
        const form = initialForm(saved);
        expect(changesToConfirm({ ...form, phone: '1', domain: ' main.test ' }, saved, label)).toEqual([]);
        expect(changesToConfirm({ ...form, domain: 'new.test', template: 'Mini' }, saved, label)).toEqual([
            { messageKey: 'admin.store.domain_confirm', params: { domain: 'new.test' } },
            { messageKey: 'admin.store.template_confirm', params: { template: 'Mini name' } },
        ]);
        expect(changesToConfirm({ ...form, domain: '' }, saved, label)[0]?.messageKey).toBe(
            'admin.store.domain_clear_confirm',
        );
    });

    it('puts the domain and the template back when declined and keeps the other edits', () => {
        const edited = { ...initialForm(saved), phone: '1', domain: 'new.test', template: 'Mini' };
        expect(withoutRiskyChanges(edited, saved)).toMatchObject({
            phone: '1',
            domain: 'main.test',
            template: 'GP247Front',
        });
    });
});
