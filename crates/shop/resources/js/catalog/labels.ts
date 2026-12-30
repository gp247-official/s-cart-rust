/**
 * Labels of the product screens: storefront-shared keys (`product.*`) come translated from the server, since the admin
 * client dictionary carries only `admin.*`, `action.*` and `validation.*` keys; other keys go through `useT`.
 *
 * AI-DLC: unit shop-admin · story US-SADM-001
 * @aidlc-unit shop-admin
 * @aidlc-story US-SADM-001
 * @aidlc-adr ADR-shop-admin-catalog-screen-composition
 */

import { useT } from '@gp247-core/lib/i18n';

/** Translator reading `labels` first, then the admin dictionary. */
export function useLabels(labels: Record<string, string> | undefined): (key: string) => string {
    const t = useT();
    return (key: string) => labels?.[key] ?? t(key);
}
