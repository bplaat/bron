/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

import { FormCheckbox } from 'plaatui';
import './member-picker.css';

// A checkbox list to pick ids from options, like the members of a group
export function MemberPicker({
    options,
    selected,
    empty,
    onChange,
}: {
    options: { id: string; label: string }[];
    selected: string[];
    empty: string;
    onChange: (selected: string[]) => void;
}) {
    if (options.length === 0) return <p class="help">{empty}</p>;
    return (
        <div class="member-picker">
            {options.map((option) => (
                <FormCheckbox
                    key={option.id}
                    label={option.label}
                    checked={selected.includes(option.id)}
                    onChange={(e) =>
                        onChange(
                            (e.target as HTMLInputElement).checked
                                ? [...selected, option.id]
                                : selected.filter((id) => id !== option.id),
                        )
                    }
                />
            ))}
        </div>
    );
}
