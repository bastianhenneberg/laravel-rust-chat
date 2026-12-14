// A file's text, as Vite's `?raw` imports it: the tests read the server's messages this way.
declare module '*?raw' {
    const text: string;
    export default text;
}
