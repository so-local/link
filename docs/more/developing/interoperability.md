# Interoperability

**Interoperability means independently built systems can work together.**
An adapter connects another service to Local Link through a contract
defining the required operations, inputs, and outputs.

## Choose What to Add

Choose the capability people need, then follow the owning interface.
These four paths extend the services Local Link can work with.

| Service | What You Add | Start Here |
|---|---|---|
| Messaging app | Talk to an agent in another chat app | [Add a Connection](modules.md#adding-a-connection) |
| Cloud provider | Manage machines and storage in another cloud | [Add a Cloud](modules.md#adding-a-cloud) |
| Agent harness | Run another agent engine through Local Link | [Add a Harness](modules.md#adding-a-harness) |
| Model router | Reach models through another provider account | [Register a Provider](../../../modules/agents/model/docs/agents/models/providers/README.md#register-a-provider) |

## Contribute the Adapter

Start from a similar adapter under `interop/`. Keep each service's
behavior with the adapter and follow [Write a Module](modules.md) for
the implementation details.

1. Open an issue describing the service and what people can do with
   the integration before writing code.
2. Implement the owning contract. Add tests with a fake service and
   document setup, credentials, and supported behavior.
3. Run the [before-push checks](guide.md#before-you-push), then follow
   [Send a Change](../README.md#send-a-change) to open a pull request.
