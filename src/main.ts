import { mount } from 'svelte';
import App from './App.svelte';
import './app.css';
import { mac } from './lib/api';
document.documentElement.classList.toggle('mac', mac);
mount(App, { target: document.getElementById('app')! });
