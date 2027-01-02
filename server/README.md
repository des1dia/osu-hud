# The replay box

`worker.js` is the server that keeps replays for friends for 14 days. It runs on the free plan of Cloudflare Workers.

- The HUD encrypts a replay before it sends it. The key is only in the chat message, so the server cannot read what it keeps.
- The server knows the IP addresses of both players for the moment of the transfer, like any website. The code writes no logs, and the request logs of Cloudflare are turned off for the server of this project.
- Anybody can send data here, but not more than 2 MB at once and 10 times a minute. The HUD of the friend checks that the data is a real osu! replay before it saves it.
- The free plan takes 1,000 replays a day and keeps 1 GB. If the server does not answer, replays go straight from HUD to HUD through a relay of iroh.

## Your own box

1. In the Cloudflare dashboard: Workers & Pages, Create application, Start with Hello World. Deploy it.
2. Workers KV, Create instance.
3. In the worker: Bindings, Add binding, KV namespace. Variable name: `REPLAYS`.
4. Edit code: paste `worker.js` and deploy.
5. Open the address of the worker. It says "It works".
6. Put the address into `src/cloud.txt` and build the HUD. An empty file turns the box off.
7. Cloudflare turns on request logs for new workers. To keep none, turn them off in the worker: Settings, Observability.
