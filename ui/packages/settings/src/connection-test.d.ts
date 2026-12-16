export function isKnownState(state: unknown): boolean;
export function connectionTestMessage(reply: unknown, label: string, fa: boolean): string;
export function connectionTestSucceeded(reply: unknown): boolean;
export function needsCredentialReentry(availability: string): boolean;
export function credentialAvailabilityMessage(availability: string, label: string, fa: boolean): string;
export function providerValidationMessage(validation: string, label: string, httpStatus: number | undefined, fa: boolean): string;
