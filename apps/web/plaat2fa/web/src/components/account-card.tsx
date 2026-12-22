/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { cx, PencilIcon, ProgressRing, RefreshIcon, showToast, SmallIconButton } from 'plaatui';
import { type Account } from '../../src-gen/api.ts';
import { useAccountCode } from '../hooks/use-account-code.ts';
import { formatCode } from '../otp.ts';
import { t } from '../services/i18n.service.ts';
import { copyText } from '../utils.ts';
import { AccountIcon } from './account-icon.tsx';
import './account-card.css';

const WARNING_SECONDS = 5;

export interface AccountCardProps {
    account: Omit<Account, 'id' | 'userId' | 'position' | 'createdAt' | 'updatedAt'> & { id?: string };
    hidden?: boolean;
    onEdit?: () => void;
}

export function AccountCard({ account, hidden = false, onEdit }: AccountCardProps) {
    const { code, remaining, period, isHotp, generate } = useAccountCode(account);
    const placeholder = '•'.repeat(account.digits);

    async function handleCopy() {
        if (!code) {
            if (isHotp) await generate();
            return;
        }
        if (await copyText(code)) showToast(t('account.copied'));
        else showToast(t('account.copy_failed'), { error: true });
    }

    return (
        <article class="account-card">
            <button
                type="button"
                class="account-card-main"
                onClick={handleCopy}
                title={t('account.copy', account.service)}
            >
                <AccountIcon service={account.service} icon={account.icon} />
                <span class="account-card-info">
                    <span class="account-card-service">{account.service}</span>
                    {account.account && <span class="account-card-name">{account.account}</span>}
                </span>
                <span class={cx('account-card-code', remaining <= WARNING_SECONDS && !isHotp && 'is-warning')}>
                    {formatCode(code && !hidden ? code : placeholder)}
                </span>
            </button>
            <span class="account-card-actions">
                {/* The countdown ring and HOTP refresh button share one fixed slot, so all cards have the same layout */}
                <span class="account-card-status">
                    {isHotp ? (
                        account.id && (
                            <SmallIconButton onClick={generate} title={t('account.generate')}>
                                <RefreshIcon class="is-sm" />
                            </SmallIconButton>
                        )
                    ) : (
                        <ProgressRing
                            value={remaining / period}
                            warning={remaining <= WARNING_SECONDS}
                            title={t('account.expires', String(remaining))}
                        />
                    )}
                </span>
                {onEdit && (
                    <SmallIconButton onClick={onEdit} title={t('account.edit', account.service)}>
                        <PencilIcon class="is-sm" />
                    </SmallIconButton>
                )}
            </span>
        </article>
    );
}
