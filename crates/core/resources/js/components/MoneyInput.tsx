/**
 * An amount of money with the code of its currency beside it (US-SADM-money-input-currency-hint): the code tells the
 * administrator which currency the figure is in; the server decides what is stored.
 *
 * AI-DLC: unit admin-shell · story US-AUI-004
 * @aidlc-unit admin-shell
 * @aidlc-story US-AUI-004
 * @aidlc-story US-UI-003
 * @aidlc-story US-SADM-money-input-currency-hint
 * @aidlc-adr ADR-admin-shell-react-component-kit
 */

type MoneyInputProps = {
    id: string;
    value: string;
    /** Currency code shown beside the field; nothing shown when unknown. */
    currency: string | null;
    /** Name of the field where no visible label belongs to it. */
    label?: string;
    disabled?: boolean;
    invalid?: boolean;
    describedById?: string;
    onChange: (value: string) => void;
    testId: string;
};

/** Decimal input with a currency adornment. */
export function MoneyInput({
    id,
    value,
    currency,
    label,
    disabled,
    invalid,
    describedById,
    onChange,
    testId,
}: MoneyInputProps) {
    return (
        <div
            className={`flex min-h-11 items-stretch overflow-hidden rounded-md border focus-within:outline-2 focus-within:outline-offset-2 focus-within:outline-brand-600 dark:focus-within:outline-brand-300 ${
                invalid ? 'border-red-600 dark:border-red-400' : 'border-field dark:border-gray-500'
            }`}
        >
            <input
                id={id}
                name={id}
                value={value}
                inputMode="decimal"
                aria-label={label}
                disabled={disabled}
                aria-invalid={invalid || undefined}
                aria-describedby={describedById}
                onChange={(event) => onChange(event.target.value)}
                className="min-w-0 flex-1 border-0 px-3 py-2 text-sm focus:outline-none dark:bg-gray-900"
                data-testid={testId}
            />
            {currency ? (
                <span
                    className="flex items-center bg-gray-50 px-3 text-sm text-gray-600 dark:bg-gray-800 dark:text-gray-300"
                    data-testid={`${testId}-currency`}
                >
                    {currency}
                </span>
            ) : null}
        </div>
    );
}
