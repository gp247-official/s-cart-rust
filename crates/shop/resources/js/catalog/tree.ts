/**
 * Category tree helpers of the catalog screens: parent options labelled with their path, without the category being
 * edited and its descendants (the server refuses those too — L6).
 *
 * AI-DLC: unit shop-admin · story US-SADM-002
 * @aidlc-unit shop-admin
 * @aidlc-story US-SADM-002
 * @aidlc-adr ADR-shop-admin-catalog-php-deviations
 */

/** A category offered as parent. */
export type ParentChoice = { id: string; label: string; parent: string | null; storeId?: string };

/** Parent options labelled with their path (`Men › Shirts`), the category itself and its descendants left out. */
export function parentOptions(choices: ParentChoice[], self: string | null): { value: string; label: string }[] {
    const byId = new Map(choices.map((choice) => [choice.id, choice]));
    const path = (choice: ParentChoice): string[] => {
        const names: string[] = [];
        const seen = new Set<string>();
        let current: ParentChoice | undefined = choice;
        while (current && !seen.has(current.id)) {
            seen.add(current.id);
            names.unshift(current.label);
            current = current.parent ? byId.get(current.parent) : undefined;
        }
        return names;
    };
    const descendsFromSelf = (choice: ParentChoice): boolean => {
        const seen = new Set<string>();
        let current: ParentChoice | undefined = choice;
        while (current && !seen.has(current.id)) {
            if (current.id === self) {
                return true;
            }
            seen.add(current.id);
            current = current.parent ? byId.get(current.parent) : undefined;
        }
        return false;
    };
    return choices
        .filter((choice) => self === null || !descendsFromSelf(choice))
        .map((choice) => ({ value: choice.id, label: path(choice).join(' › ') }));
}
