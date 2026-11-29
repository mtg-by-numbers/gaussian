// SPDX-License-Identifier: Apache-2.0
import { mount } from 'svelte';
import './app.css';
import App from './App.svelte';
import { apply, theme } from './lib/theme.svelte';

apply(theme.value);
const target = document.getElementById('app');
if (target) mount(App, { target });
