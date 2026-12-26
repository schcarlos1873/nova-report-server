-- Pastas do catálogo criadas explicitamente (podem ficar vazias). As pastas que contêm relatórios
-- continuam derivadas de `reports.folder`; o catálogo mostra a união das duas origens.
-- A raiz ('/') nunca é gravada aqui.
CREATE TABLE folders (
    path       TEXT PRIMARY KEY,
    created_by UUID REFERENCES users(id) ON DELETE SET NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT folders_path_format CHECK (path ~ '^/[^/]+(/[^/]+)*$')
);
CREATE INDEX folders_path_prefix ON folders (path text_pattern_ops);

-- Pastas já usadas por relatórios passam a existir também aqui (e todas as ancestrais), para que
-- não sumam quando o último relatório for movido para outra pasta.
INSERT INTO folders (path)
SELECT DISTINCT '/' || array_to_string((string_to_array(substr(folder, 2), '/'))[1:n], '/')
FROM reports, generate_series(1, array_length(string_to_array(substr(folder, 2), '/'), 1)) AS n
WHERE folder <> '/'
ON CONFLICT DO NOTHING;
