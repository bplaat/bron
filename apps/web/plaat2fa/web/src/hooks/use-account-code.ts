/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { useEffect, useState } from 'preact/hooks';
import { type Account } from '../../src-gen/api.ts';
import { $seconds, base32Decode, canGenerateLocally, generateCode, timeCounter } from '../otp.ts';
import { fetchOtp } from '../services/accounts.service.ts';

export type CodeAccount = Pick<Account, 'otpType' | 'secret' | 'algorithm' | 'digits' | 'period' | 'counter'> & {
    // Saved accounts have an id, then the server can generate the codes
    id?: string;
};

// The current code of an account, updated every period. HOTP codes of saved accounts are only
// generated on request, because that increments the counter on the server.
export function useAccountCode(account: CodeAccount) {
    const seconds = $seconds.value;
    const isHotp = account.otpType === 'hotp';
    const period = account.period > 0 ? account.period : 30;
    const counter = isHotp ? account.counter : timeCounter(period, seconds);
    const remaining = period - (seconds % period);
    const [code, setCode] = useState<string | null>(null);

    useEffect(() => {
        if (isHotp && account.id) return;
        if (!base32Decode(account.secret)?.length) {
            setCode(null);
            return;
        }
        let cancelled = false;
        (async (): Promise<string | null> => {
            if (canGenerateLocally) return generateCode(account, counter);
            if (!account.id) return null;
            return (await fetchOtp(account.id))?.code ?? null;
        })()
            .catch(() => null)
            .then((code) => !cancelled && setCode(code));
        return () => {
            cancelled = true;
        };
    }, [account.id, account.otpType, account.secret, account.algorithm, account.digits, counter, isHotp]);

    async function generate() {
        if (!account.id) return;
        const otp = await fetchOtp(account.id);
        if (otp) setCode(otp.code);
    }

    return { code, remaining, period, isHotp, generate };
}
