import { Companion } from './companion.js';

const roots = process.argv.slice(2);
const companion = new Companion(roots.length ? roots : ['.']);
try {
  await companion.discover();
  console.log(
    'Native discovery OK. Projects with threads:',
    companion.catalog.projects.length,
    '· supervised AgentVille threads:',
    companion.catalog.routes.length,
  );
} catch {
  console.error(
    'Discovery failed. Check the running local T3 installation and registered project folder.',
  );
  process.exitCode = 1;
}
