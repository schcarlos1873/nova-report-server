-- Associação (binding) do alias `connectionRef` de um relatório a uma fonte cadastrada
-- (equivalente a "Manage > Data sources" do SSRS). Sem binding, a execução resolve o alias pelo
-- NOME da fonte. Aliases que deixam de existir numa nova versão do .nrep ficam ignorados.
CREATE TABLE report_data_source_bindings (
    report_id      UUID NOT NULL REFERENCES reports(id) ON DELETE CASCADE,
    alias          TEXT NOT NULL,
    data_source_id UUID NOT NULL REFERENCES data_sources(id) ON DELETE RESTRICT,
    updated_by     UUID REFERENCES users(id) ON DELETE SET NULL,
    updated_at     TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (report_id, alias)
);
CREATE INDEX report_data_source_bindings_source ON report_data_source_bindings (data_source_id);
