FROM node:24-alpine AS dev

RUN corepack enable

WORKDIR /srv

# Manifests before sources keep the install layer cached across source-only changes.
COPY package.json yarn.lock .yarnrc.yml ./
RUN yarn install --immutable

COPY . .

# The Vite dev server, for docker-compose.dev.yaml. It syncs source edits into this stage.
EXPOSE 4000
CMD ["yarn", "dev", "--host", "0.0.0.0", "--port", "4000", "--strictPort"]

FROM dev AS build

RUN yarn build

# The server bundle imports `dependencies` from node_modules at run time, so the runtime image keeps
# those and drops the build tools.
RUN yarn workspaces focus --production

FROM node:24-alpine AS runtime

ENV NODE_ENV=production
ENV PORT=4000

WORKDIR /srv

COPY --from=build /srv/package.json ./
COPY --from=build /srv/node_modules ./node_modules
COPY --from=build /srv/build ./build

USER node

EXPOSE 4000
CMD ["node", "./build/index.js"]
