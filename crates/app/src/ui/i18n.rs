#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextKey {
    ClipIdentifiersTitle,
    UndoShortcutLabel,
    ExportBundlePrimary,
    ExportBlockedTitle,
    ExportWarningsTitle,
    ReturnToFixEnter,
    ExportAnyway,
    SlateAliasGuardTitle,
    KeepData,
    ResetClip,
    Cancel,
    StatusIdUnset,
    StatusScaleUnset,
    StatusExportBlocked,
    StatusExportReady,
    LowDofWarningBanner,
}

impl TextKey {
    #[cfg(test)]
    pub const ALL: [Self; 16] = [
        Self::ClipIdentifiersTitle,
        Self::UndoShortcutLabel,
        Self::ExportBundlePrimary,
        Self::ExportBlockedTitle,
        Self::ExportWarningsTitle,
        Self::ReturnToFixEnter,
        Self::ExportAnyway,
        Self::SlateAliasGuardTitle,
        Self::KeepData,
        Self::ResetClip,
        Self::Cancel,
        Self::StatusIdUnset,
        Self::StatusScaleUnset,
        Self::StatusExportBlocked,
        Self::StatusExportReady,
        Self::LowDofWarningBanner,
    ];

    pub const fn text(self, is_ja: bool) -> &'static str {
        match self {
            Self::ClipIdentifiersTitle => {
                if is_ja {
                    "0. クリップ識別子"
                } else {
                    "0. Clip Identifiers"
                }
            }
            Self::UndoShortcutLabel => {
                if is_ja {
                    "1手戻す (Ctrl+Z)"
                } else {
                    "Undo (Ctrl+Z)"
                }
            }
            Self::ExportBundlePrimary => {
                if is_ja {
                    "一括エクスポート (TSV/CSV + JSON 1.1.0)"
                } else {
                    "Export Bundle (TSV/CSV + JSON 1.1.0)"
                }
            }
            Self::ExportBlockedTitle => {
                if is_ja {
                    "エクスポート不可 — 修正が必要"
                } else {
                    "Export Blocked — Fix Required"
                }
            }
            Self::ExportWarningsTitle => {
                if is_ja {
                    "エクスポート前の確認事項"
                } else {
                    "Export Warnings"
                }
            }
            Self::ReturnToFixEnter => {
                if is_ja {
                    "修正に戻る (Enter)"
                } else {
                    "Return to Fix (Enter)"
                }
            }
            Self::ExportAnyway => {
                if is_ja {
                    "このまま出力"
                } else {
                    "Export Anyway"
                }
            }
            Self::SlateAliasGuardTitle => {
                if is_ja {
                    "計測済みクリップの slate_alias が変更されました"
                } else {
                    "Slate Alias Changed on Measured Clip"
                }
            }
            Self::KeepData => {
                if is_ja {
                    "データを保持"
                } else {
                    "Keep Data"
                }
            }
            Self::ResetClip => {
                if is_ja {
                    "計測をリセット"
                } else {
                    "Reset Clip"
                }
            }
            Self::Cancel => {
                if is_ja {
                    "キャンセル"
                } else {
                    "Cancel"
                }
            }
            Self::StatusIdUnset => {
                if is_ja {
                    "ID: 未設定"
                } else {
                    "ID: Unset"
                }
            }
            Self::StatusScaleUnset => {
                if is_ja {
                    "縮尺: 未設定"
                } else {
                    "Scale: Unset"
                }
            }
            Self::StatusExportBlocked => {
                if is_ja {
                    "出力: 要修正"
                } else {
                    "Export: Blocked"
                }
            }
            Self::StatusExportReady => {
                if is_ja {
                    "一括出力 OK"
                } else {
                    "Export Ready"
                }
            }
            Self::LowDofWarningBanner => {
                if is_ja {
                    "低自由度警告 (4〜6点): 7〜13点推奨"
                } else {
                    "Low DoF (4–6 pts): 7–13 pts recommended"
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_text_key_is_non_empty_in_en_and_ja() {
        for key in TextKey::ALL {
            assert!(!key.text(false).trim().is_empty());
            assert!(!key.text(true).trim().is_empty());
        }
    }
}
