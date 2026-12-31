import { version } from "../../package.json";

const RELEASE_CHANNEL = "Alpha";

/** Later builds of the same version add a revision, such as 0.1.1-2. */
export const RELEASE_LABEL = `${RELEASE_CHANNEL} ${version}`;
