/**
 * The administrator's own password, asked again before a change that an open session alone must not be enough for: an
 * account, a role, a permission, the mail server, an external service, raw HTML. The server checks it and limits the tries.
 *
 * AI-DLC: unit admin-shell · story US-AUI-admin-login-throttle
 * @aidlc-unit admin-shell
 * @aidlc-story US-AUI-admin-login-throttle
 */

import { useT } from '../lib/i18n';
import { describedBy, FormField, Input } from './fields';

type OwnPasswordFieldProps = {
    /** Prefix of the element id, unique on the page. */
    id: string;
    value: string;
    /** Why it is asked here. */
    hint: string;
    error?: string;
    testId: string;
    onChange: (value: string) => void;
};

/** The password field, posted as `current_password`. */
export function OwnPasswordField({ id, value, hint, error, testId, onChange }: OwnPasswordFieldProps) {
    const t = useT();
    const fieldId = `${id}-own-password`;
    return (
        <FormField id={fieldId} label={t('admin.own_password.label')} hint={hint} error={error} testId={testId}>
            <Input
                id={fieldId}
                type="password"
                autoComplete="current-password"
                value={value}
                invalid={Boolean(error)}
                describedById={describedBy(fieldId, hint, error)}
                onChange={onChange}
                testId={testId}
            />
        </FormField>
    );
}
