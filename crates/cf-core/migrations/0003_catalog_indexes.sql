-- 0003: "Son indirilenler" sıralaması ve üretici toplulaştırması için indeks.
-- Idempotent: mevcut katalogda yeniden uygulanabilir. Şema değişikliği yok (additive).
--
-- `last_downloaded_at` = MAX(downloads.updated_at) WHERE status='done' korelasyonlu
-- alt sorgusu bu indeksle (repo_id, updated_at) üzerinden çözülür.
CREATE INDEX IF NOT EXISTS idx_downloads_repo_done
    ON downloads(repo_id, updated_at) WHERE status = 'done';