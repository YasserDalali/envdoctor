export const port = process.env.PORT;
export const apiUrl = process.env.API_URL;

export function flag(name: string) {
  return process.env[name];
}
