# NovaServer Layer Contracts

This document defines the responsibilities and interfaces between the different specialized agents.

## Responsibility Matrix

| Layer | Agent | Primary Responsibility |
| :--- | :--- | :--- |
| **Orchestration** | `nova-server-orchestrator` | Task coordination and workflow management. |
| **Interface** | `nova-server-api` | REST/gRPC API and external communications. |
| **Persistence** | `nova-server-storage` | PostgreSQL schema and Data Access Layer. |
| **Core Logic** | `nova-server-engine` | Integration with `nova-engine` for execution. |
| **Security** | `nova-server-auth` | Authentication and Authorization. |
| **Quality** | `nova-server-qa` | Testing and performance validation. |
| **Documentation** | `nova-server-docs` | Generate docs in portugues Brasil |

## Workflow Rules

1. **Dependency Flow**: Changes must respect the layer hierarchy. 
   - A change in `storage` may require changes in `engine` and `api`.
   - A change in `api` must be validated by `qa`.
2. **Contract Enforcement**: When one agent makes a change that affects another, they must ensure the "Contract" (interface/API/Schema) remains compatible or is updated via the Orchestrator.
3. **Cross-Layer Coordination**: For tasks that cross multiple layers, the `nova-server-orchestrator` must lead the coordination.
